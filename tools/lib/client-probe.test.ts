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

async function startMock(malformed = false): Promise<{ server: Server; port: number; seen: string[] }> {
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
          if (state === "knownpacks" && p.id === 0x07) {
            for (let i = 0; i < 3; i++) socket.write(codec.encodePacket(0x07, Buffer.concat([encodeString(`registry:${i}`), encodeVarInt(0)])));
            socket.write(codec.encodePacket(0x0d, encodeVarInt(0)));
            socket.write(codec.encodePacket(3));
            state = "finish";
            continue;
          }
          if (state === "finish" && p.id === 3) {
            socket.write(codec.encodePacket(0x2b, Buffer.from([0, 0, 0, 1])));
            for (let i = 0; i < 2; i++) socket.write(codec.encodePacket(0x27, Buffer.alloc(300, 0x62)));
            const pos = Buffer.alloc(33);
            const view = new DataView(pos.buffer, pos.byteOffset, 33);
            view.setFloat64(0, 0); view.setFloat64(8, 64); view.setFloat64(16, 0);
            view.setFloat32(24, 0); view.setFloat32(28, 0); pos[32] = 0;
            socket.write(codec.encodePacket(0x40, Buffer.concat([pos, encodeVarInt(7)])));
            state = "play";
            continue;
          }
          if (state === "play") {
            if (p.id === 0x00) seen.push(`confirm:${decodeVarInt(p.payload, 0).value}`);
            else if (p.id === 0x04) {
              const cmd = readString(p.payload, 0).value;
              seen.push(`chat:${cmd}`);
              socket.write(codec.encodePacket(0x6c, systemChatPayload(`command received: ${cmd}`)));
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
    expect(r.registries).toBe(3);
    expect(r.chunks).toBe(2);
    expect(r.chat).toContain("command received: tps");
    expect(seen).toContain("loginstart:ProbeBot");
    expect(seen).toContain("confirm:7");
    expect(seen).toContain("chat:tps");
  } finally {
    server.close();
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
  expect(parseArgs(["--port", "25565"])).toMatchObject({ host: "127.0.0.1", port: 25565, mode: "status", timeoutMs: 5000 });
  expect(parseArgs(["--host", "example.invalid", "--port", "1", "--mode", "play", "--timeout-ms", "250"])).toMatchObject({ port: 1, mode: "play", timeoutMs: 250 });
  expect(() => parseArgs(["--bogus"])).toThrow("unknown flag");
  expect(() => parseArgs([])).toThrow("--port is required");
  expect(() => parseArgs(["--port", "0"])).toThrow("--port must be");
  expect(() => parseArgs(["--port", "25565", "--mode", "bogus"])).toThrow("--mode must be");
});

test("CLI: --help exits 0, --bogus exits 2", () => {
  const tool = join(ROOT, "tools", "client-probe.ts");
  const help = Bun.spawnSync([process.execPath, tool, "--help"], { stdout: "pipe", stderr: "pipe" });
  expect(help.exitCode).toBe(0);
  expect(new TextDecoder().decode(help.stdout)).toContain("client-probe.ts");
  const bogus = Bun.spawnSync([process.execPath, tool, "--bogus"], { stdout: "pipe", stderr: "pipe" });
  expect(bogus.exitCode).toBe(2);
});
