// client-probe: varint/frame round-trips (plain + compressed), live
// loopback status and play flows against a mock TCP server, malformed
// frame rejection, and CLI --help/--bogus exit codes.
import { expect, test } from "bun:test";
import { createServer, type Server, type Socket } from "node:net";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  FrameCodec,
  decodeVarInt,
  encodeString,
  encodeVarInt,
  formatVerdict,
  parseArgs,
  readString,
  runProbe,
  type Packet,
} from "../client-probe.ts";

test("varint round-trips and truncation/overlong rejection", () => {
  for (const v of [0, 1, 127, 128, 255, 767, 300, 2_097_152, -1, -12345]) {
    const enc = encodeVarInt(v);
    expect(decodeVarInt(enc).value).toBe(v | 0);
    expect(decodeVarInt(enc).next).toBe(enc.length);
  }
  expect(() => decodeVarInt(Buffer.from([0x80]))).toThrow("truncated varint");
  expect(() => decodeVarInt(Buffer.alloc(0))).toThrow("truncated varint");
  expect(() => decodeVarInt(Buffer.from([0x80, 0x80, 0x80, 0x80, 0x80, 0x01]))).toThrow("varint too long");
});

test("frame encode/decode round-trips plain and threshold-compressed", () => {
  const plain = new FrameCodec();
  const dec = new FrameCodec();
  const got = dec.feed(Buffer.concat([plain.encodePacket(0, Buffer.from("hello")), plain.encodePacket(7, Buffer.alloc(0))]));
  expect(got.map((p) => p.id)).toEqual([0, 7]);
  expect(got[0].payload.toString()).toBe("hello");

  const comp = new FrameCodec();
  comp.threshold = 16;
  const dec2 = new FrameCodec();
  dec2.threshold = 16;
  const big = Buffer.alloc(200, 0x61);
  const small = Buffer.from("tiny");
  const got2 = dec2.feed(Buffer.concat([comp.encodePacket(0x27, big), comp.encodePacket(9, small)]));
  expect(got2[0].id).toBe(0x27);
  expect(got2[0].payload.equals(big)).toBe(true);
  expect(got2[1].payload.equals(small)).toBe(true);

  // Split feed reassembles.
  const wire = plain.encodePacket(3, Buffer.from("chunked-data"));
  const dec3 = new FrameCodec();
  expect(dec3.feed(wire.subarray(0, 3))).toEqual([]);
  expect(dec3.feed(wire.subarray(3))[0].payload.toString()).toBe("chunked-data");
  // Bad frame length is rejected, not silently accepted.
  expect(() => dec3.feed(Buffer.from([0xff, 0xff, 0xff, 0xff, 0x7f]))).toThrow("bad frame length");
});

function readHandshake(p: Packet): number {
  const proto = decodeVarInt(p.payload, 0);
  expect(proto.value).toBe(767);
  const host = readString(p.payload, proto.next);
  const next = decodeVarInt(p.payload, host.next + 2);
  return next.value;
}

function systemChatPayload(text: string): Buffer {
  // Anonymous compound: string tag "text" holding the message, then overlay=false.
  const body = Buffer.from(text, "utf8");
  const len = Buffer.alloc(2);
  len.writeUInt16BE(body.length, 0);
  const nameLen = Buffer.alloc(2);
  nameLen.writeUInt16BE(4, 0);
  return Buffer.concat([Buffer.from([0x0a, 0x08]), nameLen, Buffer.from("text"), len, body, Buffer.from([0x00, 0x00])]);
}

type MockOpts = {
  malformed?: boolean;
  registryCount?: number;
  emitModdedPlayPackets?: boolean;
  suppressCustomPayloadReply?: boolean;
  suppressChestReply?: boolean;
  disconnectOnMove?: boolean;
};

async function startMock(malformedOrOpts: boolean | MockOpts = false): Promise<{ server: Server; port: number; seen: string[] }> {
  const {
    malformed = false,
    registryCount = 3,
    emitModdedPlayPackets = false,
    suppressCustomPayloadReply = false,
    suppressChestReply = false,
    disconnectOnMove = false,
  } = typeof malformedOrOpts === "boolean" ? { malformed: malformedOrOpts } : malformedOrOpts;
  const seen: string[] = [];
  const server = createServer((socket: Socket) => {
    const codec = new FrameCodec();
    let state = "handshake";
    socket.on("data", (chunk: Buffer) => {
      let packets: Packet[];
      try {
        packets = codec.feed(chunk);
      } catch {
        return;
      }
      for (const p of packets) {
        try {
          if (state === "handshake") {
            const next = readHandshake(p);
            state = next === 1 ? "status" : "login";
            if (malformed && next === 1) {
              socket.write(Buffer.from([0xff, 0xff, 0xff, 0xff, 0x7f]));
              return;
            }
            continue;
          }
          if (state === "status") {
            if (p.id === 0) {
              const json = JSON.stringify({ description: { text: "mock motd" }, players: { max: 20, online: 1 }, version: { name: "x", protocol: 767 } });
              socket.write(codec.encodePacket(0, encodeString(json)));
            } else if (p.id === 1) socket.write(codec.encodePacket(1, p.payload));
            continue;
          }
          if (state === "login") {
            if (p.id === 0) {
              seen.push(`loginstart:${readString(p.payload, 0).value}`);
              socket.write(codec.encodePacket(3, encodeVarInt(16)));
              codec.threshold = 16;
              const uuid = Buffer.alloc(16, 9);
              socket.write(codec.encodePacket(2, Buffer.concat([uuid, encodeString("ProbeBot"), encodeVarInt(0)])));
              state = "ack";
            }
            continue;
          }
          if (state === "ack" && p.id === 3) {
            socket.write(codec.encodePacket(0x0e, encodeVarInt(0)));
            state = "knownpacks";
            continue;
          }
          if (state === "knownpacks" && p.id === 0x02) {
            const ch = readString(p.payload, 0);
            const channels = p.payload.subarray(ch.next).toString("utf8");
            seen.push(`custom_c2s:${ch.value}:${channels}`);
            if (!suppressCustomPayloadReply) {
              socket.write(codec.encodePacket(0x01, Buffer.concat([encodeString("minecraft:register"), Buffer.from(channels, "utf8")])));
            }
            continue;
          }
          if (state === "knownpacks" && p.id === 0x07) {
            for (let i = 0; i < registryCount; i++) socket.write(codec.encodePacket(0x07, Buffer.concat([encodeString(`registry:${i}`), encodeVarInt(0)])));
            socket.write(codec.encodePacket(0x0d, encodeVarInt(0)));
            socket.write(codec.encodePacket(3));
            state = "finish";
            continue;
          }
          if (state === "finish" && p.id === 0x02) {
            const ch = readString(p.payload, 0);
            const channels = p.payload.subarray(ch.next).toString("utf8");
            seen.push(`custom_c2s:${ch.value}:${channels}`);
            if (!suppressCustomPayloadReply) {
              socket.write(codec.encodePacket(0x01, Buffer.concat([encodeString("minecraft:register"), Buffer.from(channels, "utf8")])));
            }
            continue;
          }
          if (state === "finish" && p.id === 3) {
            socket.write(codec.encodePacket(0x2b, Buffer.from([0, 0, 0, 1])));
            const gameEventValue = Buffer.alloc(4);
            gameEventValue.writeFloatBE(0, 0);
            socket.write(codec.encodePacket(0x22, Buffer.concat([Buffer.from([13]), gameEventValue])));
            socket.write(codec.encodePacket(0x0d));
            for (let i = 0; i < 2; i++) socket.write(codec.encodePacket(0x27, Buffer.alloc(300, 0x62)));
            socket.write(codec.encodePacket(0x0c, encodeVarInt(2)));
            if (emitModdedPlayPackets) {
              socket.write(codec.encodePacket(0x77, encodeVarInt(0)));
              socket.write(codec.encodePacket(0x33, Buffer.concat([encodeVarInt(1), encodeVarInt(2), Buffer.from([0x0a, 0x00])])));
              socket.write(codec.encodePacket(0x15, Buffer.from([1, 0, 0, 0, 0, 0])));
            }
            const pos = Buffer.alloc(33);
            const view = new DataView(pos.buffer, pos.byteOffset, 33);
            view.setFloat64(0, 0); view.setFloat64(8, 64); view.setFloat64(16, 0);
            view.setFloat32(24, 0); view.setFloat32(28, 0); pos[32] = 0;
            socket.write(codec.encodePacket(0x40, Buffer.concat([pos, encodeVarInt(7)])));
            const keepAlive = Buffer.alloc(8);
            keepAlive.writeBigInt64BE(0x1211cafe0001n, 0);
            socket.write(codec.encodePacket(0x26, keepAlive));
            state = "play";
            continue;
          }
          if (state === "play") {
            if (p.id === 0x00) seen.push(`confirm:${decodeVarInt(p.payload, 0).value}`);
            else if (p.id === 0x08) seen.push(`batchreceived:${p.payload.readFloatBE(0)}`);
            else if (p.id === 0x18) seen.push(`keepalive:${p.payload.readBigInt64BE(0).toString(16)}`);
            else if (p.id === 0x1b) {
              expect(p.payload.length).toBe(33);
              const view = new DataView(p.payload.buffer, p.payload.byteOffset, 33);
              const x = view.getFloat64(0, false);
              const y = view.getFloat64(8, false);
              const z = view.getFloat64(16, false);
              const yaw = view.getFloat32(24, false);
              const pitch = view.getFloat32(28, false);
              seen.push(`move:${x},${y},${z},${yaw},${pitch},${p.payload[32]}`);
              if (disconnectOnMove) {
                socket.write(codec.encodePacket(0x1d, systemChatPayload("bad move")));
                socket.end();
              }
            } else if (p.id === 0x36) {
              seen.push(`swing:${decodeVarInt(p.payload, 0).value}`);
            } else if (p.id === 0x0f) {
              expect(p.payload.length).toBe(1);
              seen.push(`close_container:${p.payload.readUInt8(0)}`);
            } else if (p.id === 0x04) {
              const cmd = readString(p.payload, 0).value;
              seen.push(`chat:${cmd}`);
              if (cmd === "chest") {
                if (!suppressChestReply) {
                  socket.write(codec.encodePacket(0x33, Buffer.concat([encodeVarInt(2), encodeVarInt(2), Buffer.from([0x0a, 0x00])])));
                  socket.write(codec.encodePacket(0x15, Buffer.concat([Buffer.from([2]), encodeVarInt(0), Buffer.from([0, 0]), encodeVarInt(1), encodeVarInt(1)])));
                }
              } else {
                socket.write(codec.encodePacket(0x6c, systemChatPayload(`command received: ${cmd}`)));
              }
            }
            continue;
          }
        } catch (e) {
          seen.push(`mock-error:${e instanceof Error ? e.message : String(e)}`);
        }
      }
    });
    socket.on("error", () => {});
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  const port = (server.address() as { port: number }).port;
  return { server, port, seen };
}

test("live loopback: status mode verifies JSON + ping/pong", async () => {
  const { server, port } = await startMock();
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "status", timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.protocol).toBe(767);
    expect(r.motd).toBe("mock motd");
    expect(r.max).toBe(20);
  } finally {
    server.close();
  }
});

test("live loopback: play mode login->config->chunks->teleport-confirm->tps chat", async () => {
  const { server, port, seen } = await startMock();
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.clients).toBe(1);
    expect(r.registries).toBe(3);
    expect(r.chunks).toBe(2);
    expect(r.terrainReady).toBe(true);
    expect(r.keepaliveAcked).toBe(true);
    expect(r.cmdReply).toBe("OK");
    expect(r.chat).toContain("command received: tps");
    expect(seen).toContain("loginstart:ProbeBot");
    expect(seen).toContain("confirm:7");
    expect(seen).toContain("batchreceived:20");
    expect(seen).toContain("keepalive:1211cafe0001");
    expect(seen).toContain("chat:tps");
    expect(formatVerdict(r)).toMatch(/^client-probe: status=OK clients=1 protocol=767 loader=vanilla custom_payloads=0 registries=3 chunks=2 terrain_ready=true keepalive_acked=true cmd_reply=OK elapsed_ms=\d+$/);
  } finally {
    server.close();
  }
});

test("live loopback: 4 concurrent play clients all pass the strict desktop join", async () => {
  const { server, port, seen } = await startMock({ registryCount: 11 });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 8000, clients: 4, expectRegistries: 11, expectChunks: 1, cmd: "tps" });
    expect(r.status).toBe("OK");
    expect(r.clients).toBe(4);
    expect(r.registries).toBe(11);
    expect(r.chunks).toBe(2);
    expect(r.terrainReady).toBe(true);
    expect(r.keepaliveAcked).toBe(true);
    expect(r.cmdReply).toBe("OK");
    expect(r.chat).toContain("command received: tps");
    const count = (prefix: string) => seen.filter((s) => s.startsWith(prefix)).length;
    expect(count("loginstart:")).toBe(4);
    expect(seen).toContain("loginstart:ProbeBot");
    expect(seen).toContain("loginstart:ProbeBot2");
    expect(seen).toContain("loginstart:ProbeBot4");
    expect(count("confirm:7")).toBe(4);
    expect(count("batchreceived:20")).toBe(4);
    expect(count("keepalive:1211cafe0001")).toBe(4);
    expect(count("chat:tps")).toBe(4);
    expect(formatVerdict(r)).toMatch(/^client-probe: status=OK clients=4 protocol=767 loader=vanilla custom_payloads=0 registries=11 chunks=2 terrain_ready=true keepalive_acked=true cmd_reply=OK elapsed_ms=\d+$/);
  } finally {
    server.close();
  }
});

test("live loopback: repeatable --cmd sends each command and awaits every reply", async () => {
  const { server, port, seen } = await startMock({ registryCount: 11 });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 8000, cmds: ["tps", "mc-hyper"] });
    expect(r.cmdReply).toBe("OK");
    expect(r.chat).toContain("command received: mc-hyper");
    expect(seen).toContain("chat:tps");
    expect(seen).toContain("chat:mc-hyper");
  } finally {
    server.close();
  }
});

test("live loopback: --expect-registries 11 against 5 registries fails (runProbe rejects, CLI exits 1)", async () => {
  const { server, port } = await startMock({ registryCount: 5 });
  try {
    await expect(runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 8000, expectRegistries: 11 })).rejects.toThrow("registries 5 < expected 11");
    const tool = join(ROOT, "tools", "client-probe.ts");
    // Async spawn (not spawnSync): the mock server lives in this process,
    // so the event loop must stay free to answer the child probe.
    const proc = Bun.spawn([process.execPath, tool, "--host", "127.0.0.1", "--port", String(port), "--mode", "play", "--expect-registries", "11", "--timeout-ms", "8000"], { stdout: "pipe", stderr: "pipe" });
    const [exitCode, stderrText] = await Promise.all([proc.exited, new Response(proc.stderr).text()]);
    expect(exitCode).toBe(1);
    expect(stderrText).toContain("registries 5 < expected 11");
  } finally {
    server.close();
  }
});

test("live loopback: --loader neoforge negotiates CustomPayloadC2S(0x02)->CustomPayloadS2C(0x01) and skips modded play packets", async () => {
  const { server, port, seen } = await startMock({ registryCount: 11, emitModdedPlayPackets: true });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", loader: "neoforge", timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.loader).toBe("neoforge");
    expect(r.customPayloads).toBe(1);
    expect(r.channelsAcked).toBe(2);
    expect(r.recipesPackets).toBe(1);
    expect(r.screenPackets).toBe(1);
    expect(r.slotPackets).toBe(1);
    expect(r.registries).toBe(11);
    expect(r.chunks).toBe(2);
    expect(r.cmdReply).toBe("OK");
    expect(seen).toContain("custom_c2s:minecraft:register:neoforge:register\0neoforge:frozen_registry_sync");
    const verdict = formatVerdict(r);
    expect(verdict.length).toBeLessThanOrEqual(1024);
    expect(verdict).toContain("loader=neoforge custom_payloads=1");
  } finally {
    server.close();
  }
});

test("live loopback: --loader fabric negotiates fabric registry sync channels", async () => {
  const { server, port, seen } = await startMock({ registryCount: 11 });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", loader: "fabric", timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.loader).toBe("fabric");
    expect(r.customPayloads).toBe(1);
    expect(r.channelsAcked).toBe(2);
    expect(seen).toContain("custom_c2s:minecraft:register:fabric:registry/sync\0fabric:registry/sync/direct");
    expect(formatVerdict(r)).toContain("loader=fabric custom_payloads=1");
  } finally {
    server.close();
  }
});

test("live loopback: --loader neoforge fails when server never sends CustomPayloadS2C(0x01)", async () => {
  const { server, port } = await startMock({ suppressCustomPayloadReply: true });
  try {
    await expect(runProbe({ host: "127.0.0.1", port, mode: "play", loader: "neoforge", timeoutMs: 400 })).rejects.toThrow("timeout");
  } finally {
    server.close();
  }
});

test("live loopback: --test-move sends SetPlayerPositionAndRotationC2S(0x1B) + SwingArmC2S(0x36) and records move_ok=true", async () => {
  const { server, port, seen } = await startMock();
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 5000, testMove: true });
    expect(r.status).toBe("OK");
    expect(r.moveOk).toBe(true);
    expect(r.chestOk).toBeUndefined();
    expect(seen).toContain("move:1,64,0,15,0,1");
    expect(seen).toContain("swing:0");
    const verdict = formatVerdict(r);
    expect(verdict.length).toBeLessThanOrEqual(1024);
    expect(verdict).toContain("move_ok=true");
    expect(verdict).not.toContain("chest_ok=");
  } finally {
    server.close();
  }
});

test("live loopback: --test-chest sends /chest, awaits 0x33 + 0x15, sends CloseContainerC2S(0x0F), records chest_ok=true", async () => {
  const { server, port, seen } = await startMock();
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "play", timeoutMs: 5000, testChest: true });
    expect(r.status).toBe("OK");
    expect(r.chestOk).toBe(true);
    expect(r.moveOk).toBeUndefined();
    expect(seen).toContain("chat:chest");
    expect(seen).toContain("close_container:2");
    expect(seen).toContain("chat:tps");
    const verdict = formatVerdict(r);
    expect(verdict.length).toBeLessThanOrEqual(1024);
    expect(verdict).toContain("chest_ok=true");
    expect(verdict).not.toContain("move_ok=");
  } finally {
    server.close();
  }
});

test("live loopback: --test-move + --test-chest + --loader neoforge ignores join burst 0x33/0x15 and closes /chest window", async () => {
  const { server, port, seen } = await startMock({ registryCount: 11, emitModdedPlayPackets: true });
  try {
    const r = await runProbe({
      host: "127.0.0.1",
      port,
      mode: "play",
      loader: "neoforge",
      timeoutMs: 5000,
      testMove: true,
      testChest: true,
    });
    expect(r.status).toBe("OK");
    expect(r.moveOk).toBe(true);
    expect(r.chestOk).toBe(true);
    expect(seen).toContain("move:1,64,0,15,0,1");
    expect(seen).toContain("swing:0");
    expect(seen).toContain("chat:chest");
    expect(seen).toContain("close_container:2");
    const verdict = formatVerdict(r);
    expect(verdict.length).toBeLessThanOrEqual(1024);
    expect(verdict).toContain("move_ok=true chest_ok=true");
  } finally {
    server.close();
  }
});

test("live loopback: --test-chest fails on timeout if server ignores /chest and --test-move fails on disconnect", async () => {
  const chestMock = await startMock({ suppressChestReply: true });
  try {
    await expect(runProbe({ host: "127.0.0.1", port: chestMock.port, mode: "play", timeoutMs: 400, testChest: true })).rejects.toThrow("timeout");
  } finally {
    chestMock.server.close();
  }
  const moveMock = await startMock({ disconnectOnMove: true });
  try {
    await expect(runProbe({ host: "127.0.0.1", port: moveMock.port, mode: "play", timeoutMs: 2000, testMove: true })).rejects.toThrow("play disconnect: bad move");
  } finally {
    moveMock.server.close();
  }
});

test("live loopback: malformed frame fails the probe", async () => {
  const { server, port } = await startMock(true);
  try {
    await expect(runProbe({ host: "127.0.0.1", port, mode: "status", timeoutMs: 2000 })).rejects.toThrow();
  } finally {
    server.close();
  }
});

test("parseArgs: defaults, explicit values, invalid flags throw", () => {
  expect(parseArgs(["--port", "25565"])).toMatchObject({ host: "127.0.0.1", port: 25565, mode: "status", timeoutMs: 5000, clients: 1, cmd: "tps", cmds: ["tps"], testMove: false, testChest: false });
  expect(parseArgs(["--host", "example.invalid", "--port", "1", "--mode", "play", "--timeout-ms", "250"])).toMatchObject({ port: 1, mode: "play", timeoutMs: 250 });
  expect(parseArgs(["--port", "1", "--mode", "play", "--loader", "neoforge", "--clients", "4", "--expect-registries", "11", "--expect-chunks", "1", "--cmd", "/tps", "--cmd", "plugins", "--test-move", "--test-chest"])).toMatchObject({ loader: "neoforge", clients: 4, expectRegistries: 11, expectChunks: 1, cmd: "tps", cmds: ["tps", "plugins"], testMove: true, testChest: true });
  expect(parseArgs(["--port", "1", "--mode", "play", "--loader", "fabric"])).toMatchObject({ loader: "fabric" });
  expect(() => parseArgs(["--bogus"])).toThrow("unknown flag");
  expect(() => parseArgs([])).toThrow("--port is required");
  expect(() => parseArgs(["--port", "0"])).toThrow("--port must be");
  expect(() => parseArgs(["--port", "25565", "--mode", "bogus"])).toThrow("--mode must be");
  expect(() => parseArgs(["--port", "25565", "--loader", "bogus"])).toThrow("--loader must be");
  expect(() => parseArgs(["--port", "25565", "--clients", "0"])).toThrow("--clients must be");
  expect(() => parseArgs(["--port", "25565", "--clients", "1.5"])).toThrow("--clients must be");
  expect(() => parseArgs(["--port", "25565", "--clients", "-1"])).toThrow("--clients must be");
  expect(() => parseArgs(["--port", "25565", "--expect-registries", "-1"])).toThrow("--expect-registries must be");
  expect(() => parseArgs(["--port", "25565", "--expect-chunks", "x"])).toThrow("--expect-chunks must be");
  expect(() => parseArgs(["--port", "25565", "--cmd", ""])).toThrow("--cmd must be");
  expect(() => parseArgs(["--port", "25565", "--cmd", "/"])).toThrow("--cmd must be");
});

test("CLI: --help exits 0, --bogus exits 2, --clients 0 exits 2", () => {
  const tool = join(ROOT, "tools", "client-probe.ts");
  const help = Bun.spawnSync([process.execPath, tool, "--help"], { stdout: "pipe", stderr: "pipe" });
  expect(help.exitCode).toBe(0);
  const helpText = new TextDecoder().decode(help.stdout);
  expect(helpText).toContain("client-probe.ts");
  expect(helpText).toContain("--clients");
  expect(helpText).toContain("--expect-registries");
  expect(helpText).toContain("--cmd");
  expect(helpText).toContain("--test-move");
  expect(helpText).toContain("--test-chest");
  const bogus = Bun.spawnSync([process.execPath, tool, "--bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(bogus.exitCode).toBe(2);
  const zeroClients = Bun.spawnSync([process.execPath, tool, "--port", "25565", "--mode", "play", "--clients", "0"], { stdout: "pipe", stderr: "pipe" });
  expect(zeroClients.exitCode).toBe(2);
  expect(new TextDecoder().decode(zeroClients.stderr)).toContain("--clients must be");
  const badLoader = Bun.spawnSync([process.execPath, tool, "--port", "25565", "--mode", "play", "--loader", "bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(badLoader.exitCode).toBe(2);
  expect(new TextDecoder().decode(badLoader.stderr)).toContain("--loader must be");
});
