// client-probe: varint/frame round-trips (plain + compressed), live
// loopback status and play flows against a mock TCP server, malformed
// frame rejection, and CLI --help/--bogus exit codes.
import { expect, test } from "bun:test";
import { createServer, type Server, type Socket } from "node:net";
import { join } from "node:path";
import { ROOT } from "./machine.ts";
import {
  FML3_HANDSHAKE_MARKER,
  FML_HANDSHAKE_MARKER,
  FrameCodec,
  PROTOCOL_1_12_2,
  PROTOCOL_1_20_1,
  PROTOCOL_1_21_1,
  decode112Chat,
  decode112Handshake,
  decode112JoinGame,
  decode112KeepAlive,
  decode112LoginSuccess,
  decode112PlayerPosLook,
  decode112SpawnPosition,
  decode1211Respawn,
  decode763ChatCommand,
  decode763Handshake,
  decode763KeepAlive,
  decode763LoginPlay,
  decode763LoginStart,
  decode763LoginSuccess,
  decode763PlayerPosition,
  decode763SpawnPosition,
  decode763SystemChat,
  decodeVarInt,
  encode112Chat,
  encode112Handshake,
  encode112KeepAlive,
  encode112LoginStart,
  encode1211Respawn,
  encode763ChatCommand,
  encode763Handshake,
  encode763KeepAlive,
  encode763LoginPlay,
  encode763LoginStart,
  encodeString,
  encodeVarInt,
  formatVerdict,
  matchesDimensionTarget,
  packBlockPos112,
  packBlockPos1211,
  parseArgs,
  readString,
  runProbe,
  type Packet,
} from "./client-probe.ts";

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
  dimRespawnName?: string;
  suppressDimRespawn?: boolean;
};

async function startMock(malformedOrOpts: boolean | MockOpts = false): Promise<{ server: Server; port: number; seen: string[] }> {
  const {
    malformed = false,
    registryCount = 3,
    emitModdedPlayPackets = false,
    suppressCustomPayloadReply = false,
    suppressChestReply = false,
    disconnectOnMove = false,
    dimRespawnName = "minecraft:the_nether",
    suppressDimRespawn = false,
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
              } else if (cmd.startsWith("dim ")) {
                if (!suppressDimRespawn) {
                  socket.write(
                    codec.encodePacket(
                      0x47,
                      encode1211Respawn({
                        dimensionType: 1,
                        dimensionName: dimRespawnName,
                        hashedSeed: 123456n,
                        gamemode: 0,
                        previousGamemode: -1,
                        isDebug: false,
                        isFlat: false,
                        deathLocation: null,
                        portalCooldown: 0,
                        dataKept: 0x03,
                      }),
                    ),
                  );
                }
                const center = Buffer.alloc(8);
                center.writeInt32BE(0, 0);
                center.writeInt32BE(0, 4);
                socket.write(codec.encodePacket(0x54, center));
                const pos = Buffer.alloc(33);
                const view = new DataView(pos.buffer, pos.byteOffset, 33);
                view.setFloat64(0, 10);
                view.setFloat64(8, 70);
                view.setFloat64(16, -10);
                view.setFloat32(24, 0);
                view.setFloat32(28, 0);
                pos[32] = 0;
                socket.write(codec.encodePacket(0x40, Buffer.concat([pos, encodeVarInt(11)])));
                socket.write(codec.encodePacket(0x6c, systemChatPayload(`dimension switched: ${dimRespawnName}`)));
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
  expect(parseArgs(["--port", "25565", "--protocol", "340", "--fml", "--mode", "play"])).toMatchObject({ protocol: 340, fml: true, mode: "play" });
  expect(parseArgs(["--port", "25565", "--protocol", "763", "--fml3", "--mode", "play"])).toMatchObject({ protocol: 763, fml3: true, mode: "play" });
  expect(parseArgs(["--port", "25565", "--mode", "play", "--test-dim", "nether"])).toMatchObject({ protocol: 767, mode: "play", testDim: "nether" });
  expect(() => parseArgs(["--port", "25565", "--protocol", "999"])).toThrow("--protocol must be");
  expect(() => parseArgs(["--port", "25565", "--protocol", "340.5"])).toThrow("--protocol must be");
  expect(() => parseArgs(["--port", "25565", "--test-dim", "  "])).toThrow("--test-dim must be");
  expect(() => parseArgs(["--port", "25565", "--protocol", "340", "--test-dim", "nether"])).toThrow("--test-dim is only supported");
  expect(() => parseArgs(["--port", "25565", "--protocol", "763", "--test-dim", "nether"])).toThrow("--test-dim is only supported");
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

test("CLI: --help exits 0, --bogus exits 2, --clients 0 exits 2, --protocol 999 exits 2", () => {
  const tool = join(ROOT, "tools", "client-probe.ts");
  const help = Bun.spawnSync([process.execPath, tool, "--help"], { stdout: "pipe", stderr: "pipe" });
  expect(help.exitCode).toBe(0);
  const helpText = new TextDecoder().decode(help.stdout);
  expect(helpText).toContain("client-probe.ts");
  expect(helpText).toContain("--protocol");
  expect(helpText).toContain("763");
  expect(helpText).toContain("--fml");
  expect(helpText).toContain("--fml3");
  expect(helpText).toContain("--clients");
  expect(helpText).toContain("--expect-registries");
  expect(helpText).toContain("--cmd");
  expect(helpText).toContain("--test-move");
  expect(helpText).toContain("--test-chest");
  expect(helpText).toContain("--test-dim");
  const bogus = Bun.spawnSync([process.execPath, tool, "--bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(bogus.exitCode).toBe(2);
  const zeroClients = Bun.spawnSync([process.execPath, tool, "--port", "25565", "--mode", "play", "--clients", "0"], { stdout: "pipe", stderr: "pipe" });
  expect(zeroClients.exitCode).toBe(2);
  expect(new TextDecoder().decode(zeroClients.stderr)).toContain("--clients must be");
  const badLoader = Bun.spawnSync([process.execPath, tool, "--port", "25565", "--mode", "play", "--loader", "bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(badLoader.exitCode).toBe(2);
  expect(new TextDecoder().decode(badLoader.stderr)).toContain("--loader must be");
  const badProto = Bun.spawnSync([process.execPath, tool, "--port", "25565", "--protocol", "999"], { stdout: "pipe", stderr: "pipe" });
  expect(badProto.exitCode).toBe(2);
  expect(new TextDecoder().decode(badProto.stderr)).toContain("--protocol must be");
});

test("1.12.2 (protocol 340) packet encode/decode round-trips and negative controls", () => {
  const hsFml = encode112Handshake("play.example.invalid", 25565, 2, true);
  const decHsFml = decode112Handshake(hsFml);
  expect(decHsFml.protocolVersion).toBe(PROTOCOL_1_12_2);
  expect(decHsFml.serverAddress).toBe(`play.example.invalid${FML_HANDSHAKE_MARKER}`);
  expect(decHsFml.cleanHost).toBe("play.example.invalid");
  expect(decHsFml.fml).toBe(true);
  expect(decHsFml.port).toBe(25565);
  expect(decHsFml.nextState).toBe(2);

  const decHsVanilla = decode112Handshake(encode112Handshake("vanilla.example.invalid", 25577, 1, false));
  expect(decHsVanilla.fml).toBe(false);
  expect(decHsVanilla.nextState).toBe(1);

  expect(readString(encode112LoginStart("ProbeBot112"), 0).value).toBe("ProbeBot112");

  const loginOk = Buffer.concat([encodeString("00000000-0000-4000-8000-000000000001"), encodeString("ProbeBot112")]);
  expect(decode112LoginSuccess(loginOk)).toEqual({
    uuid: "00000000-0000-4000-8000-000000000001",
    username: "ProbeBot112",
  });
  expect(() => decode112LoginSuccess(Buffer.concat([loginOk, Buffer.from([0x00])]))).toThrow("trailing bytes");
  expect(() => decode112LoginSuccess(encodeString("00000000-0000-4000-8000-000000000001"))).toThrow("truncated");

  const joinBuf = Buffer.alloc(11);
  joinBuf.writeInt32BE(42, 0);
  joinBuf.writeUInt8(0, 4);
  joinBuf.writeInt32BE(-1, 5);
  joinBuf.writeUInt8(2, 9);
  joinBuf.writeUInt8(100, 10);
  const joinPayload = Buffer.concat([joinBuf, encodeString("default"), Buffer.from([0x01])]);
  expect(decode112JoinGame(joinPayload)).toEqual({
    entityId: 42,
    gamemode: 0,
    dimension: -1,
    difficulty: 2,
    maxPlayers: 100,
    levelType: "default",
    reducedDebugInfo: true,
  });
  const badBoolJoin = Buffer.from(joinPayload);
  badBoolJoin[badBoolJoin.length - 1] = 2;
  expect(() => decode112JoinGame(badBoolJoin)).toThrow("invalid boolean");

  const spawnBuf = Buffer.alloc(8);
  spawnBuf.writeBigInt64BE(packBlockPos112({ x: -123, y: 72, z: -456 }), 0);
  expect(decode112SpawnPosition(spawnBuf)).toEqual({ x: -123, y: 72, z: -456 });

  const posBuf = Buffer.alloc(33);
  posBuf.writeDoubleBE(-12.5, 0);
  posBuf.writeDoubleBE(64.0, 8);
  posBuf.writeDoubleBE(99.25, 16);
  posBuf.writeFloatBE(180.0, 24);
  posBuf.writeFloatBE(-15.5, 28);
  posBuf.writeUInt8(0x05, 32);
  const posPayload = Buffer.concat([posBuf, encodeVarInt(19)]);
  expect(decode112PlayerPosLook(posPayload)).toEqual({
    x: -12.5,
    y: 64.0,
    z: 99.25,
    yaw: 180.0,
    pitch: -15.5,
    flags: 0x05,
    teleportId: 19,
  });
  const nanPos = Buffer.from(posPayload);
  nanPos.writeDoubleBE(Number.NaN, 0);
  expect(() => decode112PlayerPosLook(nanPos)).toThrow("non-finite");

  const kaBuf = encode112KeepAlive(0x0102030405060708n);
  expect(decode112KeepAlive(kaBuf)).toBe(0x0102030405060708n);
  expect(() => decode112KeepAlive(kaBuf.subarray(0, 7))).toThrow("truncated");

  const chatC2S = encode112Chat("/tps");
  expect(readString(chatC2S, 0).value).toBe("/tps");
  const chatS2C = Buffer.concat([encodeString(JSON.stringify({ text: "TPS: 20.0", extra: [{ text: " ok" }] })), Buffer.from([1])]);
  expect(decode112Chat(chatS2C)).toEqual({
    jsonData: JSON.stringify({ text: "TPS: 20.0", extra: [{ text: " ok" }] }),
    position: 1,
    text: "TPS: 20.0 ok",
  });
});

test("1.21.1 RespawnS2C (0x47) decoder handles Overworld/Nether/End, optional deathLocation, and rejects truncated/malformed buffers", () => {
  for (const [dimType, dimName, isDebug, isFlat, prevGm, dataKept] of [
    [0, "minecraft:overworld", false, false, -1, 0x03],
    [1, "minecraft:the_nether", false, false, 0, 0x01],
    [2, "minecraft:the_end", false, true, 1, 0x02],
  ] as const) {
    const encoded = encode1211Respawn({
      dimensionType: dimType,
      dimensionName: dimName,
      hashedSeed: 0x1122334455667788n,
      gamemode: 0,
      previousGamemode: prevGm,
      isDebug,
      isFlat,
      deathLocation: null,
      portalCooldown: 20,
      dataKept,
    });
    const decoded = decode1211Respawn(encoded);
    expect(decoded).toEqual({
      dimensionType: dimType,
      dimensionName: dimName,
      hashedSeed: 0x1122334455667788n,
      gamemode: 0,
      previousGamemode: prevGm,
      isDebug,
      isFlat,
      deathLocation: null,
      portalCooldown: 20,
      dataKept,
    });
  }

  const withDeath = encode1211Respawn({
    dimensionType: 1,
    dimensionName: "minecraft:the_nether",
    hashedSeed: -99n,
    gamemode: 1,
    previousGamemode: 0,
    isDebug: true,
    isFlat: false,
    deathLocation: { dimension: "minecraft:overworld", pos: { x: -42, y: -12, z: 317 } },
    portalCooldown: 0,
    dataKept: 0x01,
  });
  expect(decode1211Respawn(withDeath)).toEqual({
    dimensionType: 1,
    dimensionName: "minecraft:the_nether",
    hashedSeed: -99n,
    gamemode: 1,
    previousGamemode: 0,
    isDebug: true,
    isFlat: false,
    deathLocation: { dimension: "minecraft:overworld", pos: { x: -42, y: -12, z: 317 } },
    portalCooldown: 0,
    dataKept: 0x01,
  });

  // Truncated at every prefix fails closed.
  for (let i = 0; i < withDeath.length; i++) {
    expect(() => decode1211Respawn(withDeath.subarray(0, i))).toThrow();
  }
  // Trailing byte fails closed.
  expect(() => decode1211Respawn(Buffer.concat([withDeath, Buffer.from([0x00])]))).toThrow("trailing bytes");

  expect(matchesDimensionTarget("nether", "minecraft:the_nether")).toBe(true);
  expect(matchesDimensionTarget("end", "minecraft:the_end")).toBe(true);
  expect(matchesDimensionTarget("overworld", "minecraft:overworld")).toBe(true);
  expect(matchesDimensionTarget("nether", "minecraft:overworld")).toBe(false);
});

async function startMock112(opts: { statusProtocol?: number; modList?: Array<{ modid: string; version: string }> } = {}) {
  const seen: string[] = [];
  const server = createServer((socket: Socket) => {
    const codec = new FrameCodec();
    let state: "handshake" | "status" | "login" | "play" = "handshake";
    socket.on("data", (chunk: Buffer) => {
      let packets: Packet[];
      try {
        packets = codec.feed(chunk);
      } catch {
        return;
      }
      for (const p of packets) {
        if (state === "handshake") {
          const hs = decode112Handshake(p.payload);
          seen.push(`hs:${hs.protocolVersion}:${hs.fml}:${hs.cleanHost}:${hs.nextState}`);
          state = hs.nextState === 1 ? "status" : "login";
          continue;
        }
        if (state === "status") {
          if (p.id === 0x00) {
            const modList = opts.modList ?? [
              { modid: "fml", version: "8.0.99" },
              { modid: "sample_mod", version: "1.2.3" },
            ];
            const json = JSON.stringify({
              version: { name: "1.12.2", protocol: opts.statusProtocol ?? PROTOCOL_1_12_2 },
              players: { max: 50, online: 2, sample: [] },
              description: { text: "1.12.2 FML Mock" },
              modinfo: { type: "FML", modList },
            });
            socket.write(codec.encodePacket(0x00, encodeString(json)));
          } else if (p.id === 0x01) {
            socket.write(codec.encodePacket(0x01, p.payload));
          }
          continue;
        }
        if (state === "login") {
          if (p.id === 0x00) {
            const username = readString(p.payload, 0).value;
            seen.push(`login112:${username}`);
            socket.write(codec.encodePacket(0x03, encodeVarInt(16)));
            codec.threshold = 16;
            socket.write(
              codec.encodePacket(
                0x02,
                Buffer.concat([encodeString("00000000-0000-4000-8000-000000000042"), encodeString(username)]),
              ),
            );
            state = "play";
            // Emit 1.12.2 Play burst immediately (no Configuration state).
            const joinFixed = Buffer.alloc(11);
            joinFixed.writeInt32BE(7, 0);
            joinFixed.writeUInt8(0, 4);
            joinFixed.writeInt32BE(0, 5);
            joinFixed.writeUInt8(2, 9);
            joinFixed.writeUInt8(20, 10);
            socket.write(codec.encodePacket(0x23, Buffer.concat([joinFixed, encodeString("default"), Buffer.from([0])])));
            const spawnPos = Buffer.alloc(8);
            spawnPos.writeBigInt64BE(packBlockPos112({ x: 8, y: 64, z: -8 }), 0);
            socket.write(codec.encodePacket(0x46, spawnPos));
            const posBuf = Buffer.alloc(33);
            posBuf.writeDoubleBE(8.5, 0);
            posBuf.writeDoubleBE(64.0, 8);
            posBuf.writeDoubleBE(-7.5, 16);
            posBuf.writeFloatBE(0, 24);
            posBuf.writeFloatBE(0, 28);
            posBuf.writeUInt8(0, 32);
            socket.write(codec.encodePacket(0x2f, Buffer.concat([posBuf, encodeVarInt(3)])));
            socket.write(codec.encodePacket(0x1f, encode112KeepAlive(0x340cafe0001n)));
          }
          continue;
        }
        if (state === "play") {
          if (p.id === 0x00) seen.push(`tp112:${decodeVarInt(p.payload, 0).value}`);
          else if (p.id === 0x0b) seen.push(`ka112:${decode112KeepAlive(p.payload).toString(16)}`);
          else if (p.id === 0x02) {
            const msg = readString(p.payload, 0).value;
            seen.push(`chat112:${msg}`);
            const replyJson = JSON.stringify({ text: `1.12.2 reply: ${msg}` });
            socket.write(codec.encodePacket(0x0f, Buffer.concat([encodeString(replyJson), Buffer.from([1])])));
          }
        }
      }
    });
    socket.on("error", () => {});
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  const port = (server.address() as { port: number }).port;
  return { server, port, seen };
}

test("live loopback: 1.12.2 --protocol 340 --fml --mode status validates protocol=340 and modinfo.modList", async () => {
  const { server, port, seen } = await startMock112({
    modList: [
      { modid: "fml", version: "8.0" },
      { modid: "mod_alpha", version: "1.0" },
      { modid: "mod_beta", version: "2.0" },
    ],
  });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "status", protocol: 340, fml: true, timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.protocol).toBe(340);
    expect(r.fml).toBe(true);
    expect(r.fmlMods).toBe(3);
    expect(r.motd).toBe("1.12.2 FML Mock");
    expect(seen).toContain("hs:340:true:127.0.0.1:1");
    expect(formatVerdict(r)).toContain("protocol=340 fml=true fml_mods=3");
  } finally {
    server.close();
  }

  const badProto = await startMock112({ statusProtocol: PROTOCOL_1_21_1 });
  try {
    await expect(runProbe({ host: "127.0.0.1", port: badProto.port, mode: "status", protocol: 340, fml: true, timeoutMs: 2000 })).rejects.toThrow("version.protocol=340");
  } finally {
    badProto.server.close();
  }
});

test("live loopback: 1.12.2 --protocol 340 --fml --mode play --cmd /tps completes login->play->keepalive->chat", async () => {
  const { server, port, seen } = await startMock112();
  try {
    const r = await runProbe({
      host: "127.0.0.1",
      port,
      mode: "play",
      protocol: 340,
      fml: true,
      cmd: "/tps",
      timeoutMs: 5000,
    });
    expect(r.status).toBe("OK");
    expect(r.protocol).toBe(340);
    expect(r.fml).toBe(true);
    expect(r.keepaliveAcked).toBe(true);
    expect(r.cmdReply).toBe("OK");
    expect(r.chat).toBe("1.12.2 reply: /tps");
    expect(seen).toContain("hs:340:true:127.0.0.1:2");
    expect(seen).toContain("login112:ProbeBot");
    expect(seen).toContain("tp112:3");
    expect(seen).toContain("ka112:340cafe0001");
    expect(seen).toContain("chat112:/tps");
    expect(formatVerdict(r)).toContain("protocol=340 fml=true fml_mods=0");
  } finally {
    server.close();
  }
});

test("live loopback: 1.21.1 --test-dim verifies RespawnS2C(0x47), SetCenterChunk, PositionSync, and SystemChat; fails closed on missing or mismatched RespawnS2C", async () => {
  const okMock = await startMock({ dimRespawnName: "minecraft:the_nether" });
  try {
    const r = await runProbe({
      host: "127.0.0.1",
      port: okMock.port,
      mode: "play",
      testDim: "nether",
      timeoutMs: 5000,
    });
    expect(r.status).toBe("OK");
    expect(r.dimOk).toBe(true);
    expect(r.dimName).toBe("minecraft:the_nether");
    expect(okMock.seen).toContain("chat:dim nether");
    expect(okMock.seen).toContain("confirm:11");
    expect(okMock.seen).toContain("chat:tps");
    expect(formatVerdict(r)).toContain("dim_ok=true");
  } finally {
    okMock.server.close();
  }

  const mismatchMock = await startMock({ dimRespawnName: "minecraft:overworld" });
  try {
    await expect(
      runProbe({ host: "127.0.0.1", port: mismatchMock.port, mode: "play", testDim: "end", timeoutMs: 2000 }),
    ).rejects.toThrow("respawn dimension mismatch");
  } finally {
    mismatchMock.server.close();
  }

  const missingRespawnMock = await startMock({ suppressDimRespawn: true });
  try {
    await expect(
      runProbe({ host: "127.0.0.1", port: missingRespawnMock.port, mode: "play", testDim: "nether", timeoutMs: 400 }),
    ).rejects.toThrow("timeout");
  } finally {
    missingRespawnMock.server.close();
  }
});

function buildMinimalRegistryCodecNbt(): Buffer {
  // Named root compound "": { "test:key": "val", "test:list": [1, 2] }
  const key1 = Buffer.from("test:key", "utf8");
  const val1 = Buffer.from("val", "utf8");
  const key2 = Buffer.from("test:list", "utf8");
  const u16 = (n: number) => {
    const b = Buffer.alloc(2);
    b.writeUInt16BE(n, 0);
    return b;
  };
  const i32 = (n: number) => {
    const b = Buffer.alloc(4);
    b.writeInt32BE(n, 0);
    return b;
  };
  return Buffer.concat([
    Buffer.from([0x0a, 0x00, 0x00]),
    Buffer.from([0x08]), u16(key1.length), key1, u16(val1.length), val1,
    Buffer.from([0x09]), u16(key2.length), key2, Buffer.from([0x03]), i32(2), i32(1), i32(2),
    Buffer.from([0x00]),
  ]);
}

test("1.20.1 (protocol 763) packet encode/decode round-trips and negative controls", () => {
  const hsFml3 = encode763Handshake("play.example.invalid", 25565, 2, true);
  const decHsFml3 = decode763Handshake(hsFml3);
  expect(decHsFml3.protocolVersion).toBe(PROTOCOL_1_20_1);
  expect(decHsFml3.serverAddress).toBe(`play.example.invalid${FML3_HANDSHAKE_MARKER}`);
  expect(decHsFml3.cleanHost).toBe("play.example.invalid");
  expect(decHsFml3.fml3).toBe(true);
  expect(decHsFml3.port).toBe(25565);
  expect(decHsFml3.nextState).toBe(2);

  const decHsVanilla = decode763Handshake(encode763Handshake("vanilla.example.invalid", 25577, 1, false));
  expect(decHsVanilla.fml3).toBe(false);
  expect(decHsVanilla.nextState).toBe(1);

  const lsNoUuid = encode763LoginStart("ProbeBot763");
  const decLsNoUuid = decode763LoginStart(lsNoUuid);
  expect(decLsNoUuid.username).toBe("ProbeBot763");
  expect(decLsNoUuid.playerUuid).toBeNull();

  const sampleUuid = Buffer.alloc(16, 0x3a);
  const lsWithUuid = encode763LoginStart("ProbeBot763", sampleUuid);
  const decLsWithUuid = decode763LoginStart(lsWithUuid);
  expect(decLsWithUuid.username).toBe("ProbeBot763");
  expect(decLsWithUuid.playerUuid?.equals(sampleUuid)).toBe(true);
  expect(() => decode763LoginStart(lsWithUuid.subarray(0, lsWithUuid.length - 1))).toThrow("truncated");

  const loginOk = Buffer.concat([sampleUuid, encodeString("ProbeBot763"), encodeVarInt(0)]);
  const decLoginOk = decode763LoginSuccess(loginOk);
  expect(decLoginOk.uuid.equals(sampleUuid)).toBe(true);
  expect(decLoginOk.username).toBe("ProbeBot763");
  expect(decLoginOk.propertiesCount).toBe(0);
  expect(() => decode763LoginSuccess(Buffer.concat([loginOk, Buffer.from([0x00])]))).toThrow("trailing bytes");
  expect(() => decode763LoginSuccess(sampleUuid.subarray(0, 15))).toThrow("truncated");

  const nbt = buildMinimalRegistryCodecNbt();
  const lpPayload = encode763LoginPlay({
    entityId: 17,
    isHardcore: false,
    gamemode: 0,
    previousGamemode: -1,
    dimensionNames: ["minecraft:overworld", "minecraft:the_nether"],
    registryCodecNbt: nbt,
    dimensionType: "minecraft:overworld",
    dimensionName: "minecraft:overworld",
    hashedSeed: 0x0102030405060708n,
    maxPlayers: 20,
    viewDistance: 10,
    simulationDistance: 10,
    reducedDebugInfo: false,
    enableRespawnScreen: true,
    isDebug: false,
    isFlat: false,
    deathLocation: { dimension: "minecraft:overworld", pos: { x: -12, y: 70, z: 34 } },
    portalCooldown: 0,
  });
  const decLp = decode763LoginPlay(lpPayload);
  expect(decLp.entityId).toBe(17);
  expect(decLp.previousGamemode).toBe(-1);
  expect(decLp.dimensionNames).toEqual(["minecraft:overworld", "minecraft:the_nether"]);
  expect(decLp.registryCodecNbt.equals(nbt)).toBe(true);
  expect(decLp.deathLocation).toEqual({ dimension: "minecraft:overworld", pos: { x: -12, y: 70, z: 34 } });
  expect(() => decode763LoginPlay(Buffer.concat([lpPayload, Buffer.from([0x00])]))).toThrow("trailing bytes");
  expect(() => decode763LoginPlay(lpPayload.subarray(0, 20))).toThrow("truncated");

  const spawnBuf = Buffer.alloc(12);
  spawnBuf.writeBigInt64BE(packBlockPos1211({ x: -100, y: 65, z: 250 }), 0);
  spawnBuf.writeFloatBE(90.5, 8);
  expect(decode763SpawnPosition(spawnBuf)).toEqual({ pos: { x: -100, y: 65, z: 250 }, angle: 90.5 });

  const posBuf = Buffer.alloc(33);
  posBuf.writeDoubleBE(12.5, 0);
  posBuf.writeDoubleBE(64.0, 8);
  posBuf.writeDoubleBE(-8.25, 16);
  posBuf.writeFloatBE(45.0, 24);
  posBuf.writeFloatBE(-10.0, 28);
  posBuf.writeUInt8(0x00, 32);
  expect(decode763PlayerPosition(Buffer.concat([posBuf, encodeVarInt(11)]))).toEqual({
    x: 12.5,
    y: 64.0,
    z: -8.25,
    yaw: 45.0,
    pitch: -10.0,
    flags: 0,
    teleportId: 11,
  });

  const kaBuf = encode763KeepAlive(0x763cafe0001n);
  expect(decode763KeepAlive(kaBuf)).toBe(0x763cafe0001n);

  const cmdBuf = encode763ChatCommand("/tps", 1700000000000n, 42n);
  const decCmd = decode763ChatCommand(cmdBuf);
  expect(decCmd).toEqual({ command: "tps", timestamp: 1700000000000n, salt: 42n });
  // Trailing 5 bytes must be: 0 sigs (0x00), 0 ack (0x00), 3 zero bitset bytes (0x00,0x00,0x00).
  expect(cmdBuf.subarray(cmdBuf.length - 5).equals(Buffer.from([0, 0, 0, 0, 0]))).toBe(true);

  const sysChatBuf = Buffer.concat([
    encodeString(JSON.stringify({ text: "TPS: 20.0", extra: [{ text: " (763)" }] })),
    Buffer.from([0]),
  ]);
  expect(decode763SystemChat(sysChatBuf)).toEqual({
    jsonContent: JSON.stringify({ text: "TPS: 20.0", extra: [{ text: " (763)" }] }),
    overlay: false,
    text: "TPS: 20.0 (763)",
  });
});

async function startMock763(opts: { statusProtocol?: number; mods?: Array<{ modId: string; modmarker: string }> } = {}) {
  const seen: string[] = [];
  const server = createServer((socket: Socket) => {
    const codec = new FrameCodec();
    let state: "handshake" | "status" | "login" | "play" = "handshake";
    socket.on("data", (chunk: Buffer) => {
      let packets: Packet[];
      try {
        packets = codec.feed(chunk);
      } catch {
        return;
      }
      for (const p of packets) {
        if (state === "handshake") {
          const hs = decode763Handshake(p.payload);
          seen.push(`hs:${hs.protocolVersion}:${hs.fml3}:${hs.cleanHost}:${hs.nextState}`);
          state = hs.nextState === 1 ? "status" : "login";
          continue;
        }
        if (state === "status") {
          if (p.id === 0x00) {
            const mods = opts.mods ?? [
              { modId: "fml3", modmarker: "47.2.0" },
              { modId: "sample_mod", modmarker: "1.0.0" },
            ];
            const json = JSON.stringify({
              version: { name: "1.20.1", protocol: opts.statusProtocol ?? PROTOCOL_1_20_1 },
              players: { max: 40, online: 1, sample: [] },
              description: { text: "1.20.1 FML3 Mock" },
              forgeData: { fmlNetworkVersion: 3, mods, channels: [] },
            });
            socket.write(codec.encodePacket(0x00, encodeString(json)));
          } else if (p.id === 0x01) {
            socket.write(codec.encodePacket(0x01, p.payload));
          }
          continue;
        }
        if (state === "login") {
          if (p.id === 0x00) {
            const ls = decode763LoginStart(p.payload);
            seen.push(`login763:${ls.username}:${ls.playerUuid !== null}`);
            socket.write(codec.encodePacket(0x03, encodeVarInt(16)));
            codec.threshold = 16;
            const uuid = Buffer.alloc(16, 0x42);
            socket.write(codec.encodePacket(0x02, Buffer.concat([uuid, encodeString(ls.username), encodeVarInt(0)])));
            state = "play";
            // Straight into Play (no Configuration phase in 1.20.1).
            socket.write(
              codec.encodePacket(
                0x28,
                encode763LoginPlay({
                  entityId: 9,
                  isHardcore: false,
                  gamemode: 0,
                  previousGamemode: -1,
                  dimensionNames: ["minecraft:overworld"],
                  registryCodecNbt: buildMinimalRegistryCodecNbt(),
                  dimensionType: "minecraft:overworld",
                  dimensionName: "minecraft:overworld",
                  hashedSeed: 123456789n,
                  maxPlayers: 40,
                  viewDistance: 10,
                  simulationDistance: 10,
                  reducedDebugInfo: false,
                  enableRespawnScreen: true,
                  isDebug: false,
                  isFlat: false,
                  deathLocation: null,
                  portalCooldown: 0,
                }),
              ),
            );
            const spawnPos = Buffer.alloc(12);
            spawnPos.writeBigInt64BE(packBlockPos1211({ x: 0, y: 64, z: 0 }), 0);
            spawnPos.writeFloatBE(0, 8);
            socket.write(codec.encodePacket(0x50, spawnPos));
            const posBuf = Buffer.alloc(33);
            posBuf.writeDoubleBE(0.5, 0);
            posBuf.writeDoubleBE(64.0, 8);
            posBuf.writeDoubleBE(0.5, 16);
            posBuf.writeFloatBE(0, 24);
            posBuf.writeFloatBE(0, 28);
            posBuf.writeUInt8(0, 32);
            socket.write(codec.encodePacket(0x3c, Buffer.concat([posBuf, encodeVarInt(5)])));
            socket.write(codec.encodePacket(0x23, encode763KeepAlive(0x763beef0001n)));
          }
          continue;
        }
        if (state === "play") {
          if (p.id === 0x00) seen.push(`tp763:${decodeVarInt(p.payload, 0).value}`);
          else if (p.id === 0x12) seen.push(`ka763:${decode763KeepAlive(p.payload).toString(16)}`);
          else if (p.id === 0x04) {
            const cmd = decode763ChatCommand(p.payload);
            seen.push(`cmd763:${cmd.command}`);
            const replyJson = JSON.stringify({ text: `1.20.1 reply: ${cmd.command}` });
            socket.write(codec.encodePacket(0x64, Buffer.concat([encodeString(replyJson), Buffer.from([0])])));
          }
        }
      }
    });
    socket.on("error", () => {});
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  const port = (server.address() as { port: number }).port;
  return { server, port, seen };
}

test("live loopback: 1.20.1 --protocol 763 --fml3 --mode status validates protocol=763 and forgeData.mods", async () => {
  const { server, port, seen } = await startMock763({
    mods: [
      { modId: "fml3", modmarker: "47.2.0" },
      { modId: "mod_alpha", modmarker: "1.0" },
      { modId: "mod_beta", modmarker: "2.0" },
    ],
  });
  try {
    const r = await runProbe({ host: "127.0.0.1", port, mode: "status", protocol: 763, fml3: true, timeoutMs: 5000 });
    expect(r.status).toBe("OK");
    expect(r.protocol).toBe(763);
    expect(r.fml3).toBe(true);
    expect(r.fml3Mods).toBe(3);
    expect(r.motd).toBe("1.20.1 FML3 Mock");
    expect(seen).toContain("hs:763:true:127.0.0.1:1");
    expect(formatVerdict(r)).toContain("protocol=763 fml3=true fml3_mods=3");
  } finally {
    server.close();
  }

  const badProto = await startMock763({ statusProtocol: PROTOCOL_1_21_1 });
  try {
    await expect(runProbe({ host: "127.0.0.1", port: badProto.port, mode: "status", protocol: 763, fml3: true, timeoutMs: 2000 })).rejects.toThrow("version.protocol=763");
  } finally {
    badProto.server.close();
  }
});

test("live loopback: 1.20.1 --protocol 763 --fml3 --mode play --cmd /tps completes login->play->keepalive->ChatCommand->SystemChat", async () => {
  const { server, port, seen } = await startMock763();
  try {
    const r = await runProbe({
      host: "127.0.0.1",
      port,
      mode: "play",
      protocol: 763,
      fml3: true,
      cmd: "/tps",
      timeoutMs: 5000,
    });
    expect(r.status).toBe("OK");
    expect(r.protocol).toBe(763);
    expect(r.fml3).toBe(true);
    expect(r.keepaliveAcked).toBe(true);
    expect(r.cmdReply).toBe("OK");
    expect(r.chat).toBe("1.20.1 reply: tps");
    expect(seen).toContain("hs:763:true:127.0.0.1:2");
    expect(seen).toContain("login763:ProbeBot:false");
    expect(seen).toContain("tp763:5");
    expect(seen).toContain("ka763:763beef0001");
    expect(seen).toContain("cmd763:tps");
    expect(formatVerdict(r)).toContain("protocol=763 fml3=true fml3_mods=0");

    // Also exercise the CLI entrypoint end-to-end against the 763 loopback mock.
    const tool = join(ROOT, "tools", "client-probe.ts");
    const proc = Bun.spawn(
      [process.execPath, tool, "--host", "127.0.0.1", "--port", String(port), "--protocol", "763", "--fml3", "--mode", "play", "--cmd", "/tps", "--timeout-ms", "5000"],
      { stdout: "pipe", stderr: "pipe" },
    );
    const [exitCode, stdoutText] = await Promise.all([proc.exited, new Response(proc.stdout).text()]);
    expect(exitCode).toBe(0);
    expect(stdoutText).toContain("protocol=763 fml3=true fml3_mods=0");
    expect(stdoutText).toContain("cmd_reply=OK");
  } finally {
    server.close();
  }
});
