// Plays a recorded session into a running server over real connections, in real time: the server list's
// question, the player's TCP stream with its framing and compression, and the commands over RCON.
// It reads frames as strictly as the game's own client, which leaves over a badly framed packet.
import { spawn } from "node:child_process";
import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";
import type { Line } from "./pack.ts";

const varint = (n: number) => { const out: number[] = []; let v = n >>> 0; do { out.push(v > 127 ? (v & 127) | 128 : v); v >>>= 7; } while (v); return Buffer.from(out); };
/** The number at `at` and where it ends, or null when it is not all there. */
function readVarint(b: Buffer, at: number): [number, number] | null {
  let v = 0;
  for (let i = 0; i < 5; i++) {
    if (at + i >= b.length) return null;
    v |= (b[at + i] & 127) << (7 * i);
    if (b[at + i] < 128) return [v, at + i + 1];
  }
  throw new Error("a number of more than five bytes");
}

/** What a session's `P` lines say of the connection itself. */
export function wireFacts(all: Line[]): [string, string][] {
  const said = all.filter((l) => l.kind === "P").map((l) => [l.rest.slice(0, l.rest.indexOf(" ")), l.rest.slice(l.rest.indexOf(" ") + 1)]);
  const of = (what: string) => said.filter(([k]) => k === what).map(([, v]) => v);
  const status = of("status")[0];
  // A text that is only its words may be sent as those words.
  const plain = (v: unknown) => (v && typeof v === "object" && Object.keys(v).join() === "text" ? (v as { text: string }).text : v);
  return [
    ...Object.entries(status ? (JSON.parse(status) as object) : {}).filter(([k]) => k !== "favicon").map(([k, v]): [string, string] => [`list ${k}`, JSON.stringify(plain(v))]),
    ["list ping", of("pong").join(" ")],
    ["compression from", of("compression").join(" ")],
    ["compression kept to", [...new Set(of("framing"))].join(", ") || "yes"],
  ];
}

/** One connection's frames, in order, as the client would accept them. */
class Wire {
  threshold = -1;
  buffered: Buffer = Buffer.alloc(0);
  constructor(readonly socket: Socket, readonly got: (packet: Buffer) => void, readonly odd: (what: string) => void) {
    socket.setNoDelay(true);
    socket.on("data", (d) => { try { this.read(d as Buffer); } catch (e) { socket.destroy(e as Error); } });
  }
  read(d: Buffer) {
    this.buffered = Buffer.concat([this.buffered, d]);
    for (;;) {
      const size = readVarint(this.buffered, 0);
      if (!size) return;
      if (size[1] > 3) throw new Error("a frame longer than 21 bits can say");
      if (this.buffered.length < size[0] + size[1]) return;
      let frame = this.buffered.subarray(size[1], size[0] + size[1]);
      this.buffered = this.buffered.subarray(size[0] + size[1]);
      if (this.threshold >= 0) {
        const claims = readVarint(frame, 0)!;
        frame = frame.subarray(claims[1]);
        if (claims[0] === 0 ? frame.length >= this.threshold : claims[0] < this.threshold) this.odd(claims[0] ? "a small packet comes compressed" : "a big packet comes plain");
        if (claims[0]) {
          frame = inflateSync(frame);
          if (frame.length !== claims[0]) throw new Error(`a compressed packet claims ${claims[0]} bytes and has ${frame.length}`);
        }
      }
      this.got(frame);
    }
  }
  send(packet: Buffer) {
    const body = this.threshold < 0 ? packet : packet.length >= this.threshold ? Buffer.concat([varint(packet.length), deflateSync(packet)]) : Buffer.concat([varint(0), packet]);
    this.socket.write(Buffer.concat([varint(body.length), body]));
  }
}

const open = (port: number) => new Promise<Socket>((done, fail) => { const s = connect(port, "127.0.0.1", () => done(s)); s.once("error", fail); });
const pause = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** The answer the server list gets, as `P` lines. */
async function serverList(port: number, say: (what: string) => void) {
  const socket = await open(port), answers: Buffer[] = [];
  let wake = () => {};
  const wire = new Wire(socket, (p) => { answers.push(p); wake(); }, () => {});
  const answer = async (n: number) => { while (answers.length < n && !socket.destroyed) await Promise.race([new Promise<void>((r) => { wake = r; }), pause(2000).then(() => socket.destroy())]); return answers[n - 1]; };
  const host = Buffer.from("127.0.0.1"), at = Buffer.alloc(2);
  at.writeUInt16BE(port);
  wire.send(Buffer.concat([varint(0), varint(767), varint(host.length), host, at, varint(1)]));
  wire.send(Buffer.from([0]));
  const list = await answer(1);
  if (list) say(`status ${list.subarray(readVarint(list, 1)![1])}`);
  wire.send(Buffer.from([1, 0, 0, 0, 0, 0, 0, 4, 0xd2]));
  const pong = await answer(2);
  if (pong) say(`pong ${pong.subarray(1).toString("hex")}`);
  socket.destroy();
}

async function rcon(port: number, password: string) {
  const socket = await open(port);
  let held = Buffer.alloc(0), wake = () => {};
  socket.on("data", (d) => { held = Buffer.concat([held, d as Buffer]); wake(); });
  const ask = async (type: number, text: string) => {
    const said = Buffer.from(text), b = Buffer.alloc(said.length + 14);
    b.writeInt32LE(said.length + 10, 0); b.writeInt32LE(7, 4); b.writeInt32LE(type, 8); said.copy(b, 12);
    socket.write(b);
    const late = Date.now() + 5000;
    while (held.length < 4 || held.length < held.readInt32LE(0) + 4) {
      if (Date.now() > late || socket.destroyed) throw new Error(`RCON did not answer ${type === 3 ? "the password" : text}`);
      await Promise.race([new Promise<void>((r) => { wake = r; }), pause(200)]);
    }
    const size = held.readInt32LE(0) + 4, id = held.readInt32LE(4), reply = held.subarray(12, size - 2).toString();
    held = held.subarray(size);
    if (id !== 7) throw new Error("RCON refused the password");
    return reply;
  };
  await ask(3, password);
  return { ask: (text: string) => ask(2, text), close: () => socket.destroy() };
}

/** Starts `cmd`, plays the recorded `input` to it and returns what it sent as trace lines on the recording's clock,
 * or why it could not be played to the end. */
export async function overSocket(cmd: string[], cwd: string, password: string, input: Line[]): Promise<{ lines: Line[]; died: string }> {
  const server = spawn(cmd[0], cmd.slice(1), { cwd, stdio: ["ignore", "pipe", "pipe"] });
  const out: Line[] = [];
  let text = "", exited = false;
  server.on("error", () => (exited = true));
  server.on("exit", () => (exited = true));
  for (const s of [server.stdout, server.stderr]) s.on("data", (d) => (text += d));
  try {
    const patience = Date.now() + 30_000;
    while (!/^READY .*$/m.test(text)) {
      if (exited || Date.now() > patience) throw new Error(`the server did not start: ${text.trim().split("\n").at(-1)}`);
      await pause(10);
    }
    const [port, admin] = ["port", "rcon_port"].map((k) => Number(new RegExp(`^READY .*\\b${k}=(\\d+)`, "m").exec(text)![1]));
    const first = input[0].at;
    await serverList(port, (rest) => out.push({ at: first, kind: "P", rest }));
    const commands = await rcon(admin, password), socket = await open(port);
    // The recording's clock: time spent waiting for the server to let the client go on is not on it.
    let zero = performance.now() - first, phase: "login" | "configuration" | "play" = "login", failed = "", last = first;
    const now = () => Math.round(performance.now() - zero), stamp = () => (last = Math.max(last, now())), seen = new Set<string>(), windows: number[] = [], theirs: number[] = [];
    let teleport = 0;
    const wire = new Wire(socket, (packet) => {
      const id = packet[0], body = packet.subarray(1);
      out.push({ at: stamp(), kind: "S", rest: packet.toString("hex") });
      seen.add(`${phase} ${id}`);
      if (phase === "login") {
        if (id === 3) { wire.threshold = readVarint(body, 0)![0]; out.push({ at: stamp(), kind: "P", rest: `compression ${wire.threshold}` }); }
        if (id === 0) failed = `the server refused the login: ${body.toString()}`;
      } else if (phase === "play") {
        if (id === 0x26) wire.send(Buffer.concat([Buffer.from([0x18]), body]));
        if (id === 0x40) teleport = readVarint(body, 33)![0];
        if (id === 0x33) windows.push(readVarint(body, 0)![0]);
        if (id === 0x1d) failed = "the server disconnected the player";
      }
    }, (what) => out.push({ at: stamp(), kind: "P", rest: `framing ${what}` }));
    socket.on("error", (e) => (failed ||= `the connection broke: ${e.message}`));
    socket.on("close", () => (failed ||= "the server closed the connection"));
    /** What the server must have said before the client could send this. */
    const needs = (id: number) => (phase === "login" ? (id === 3 ? "login 2" : "") : phase === "configuration" ? (id === 3 ? "configuration 3" : id === 7 ? "configuration 14" : "") : id === 0 ? "play 64" : "");
    for (const l of input) {
      while (!failed && now() < l.at) await pause(Math.min(20, l.at - now()));
      if (failed) break;
      if (l.kind === "R") {
        const reply = await commands.ask(l.rest);
        out.push({ at: l.at, kind: "R", rest: reply });
      } else if (l.kind === "S" && l.rest.startsWith("33")) theirs.push(readVarint(Buffer.from(l.rest, "hex"), 1)![0]);
      else if (l.kind === "C") {
        let packet = Buffer.from(l.rest, "hex");
        const id = packet[0], need = needs(id), from = performance.now();
        while (need && !seen.has(need) && !failed) {
          if (performance.now() - from > 10_000) failed = `the server never let the client go on (${need})`;
          await pause(2);
        }
        if (need && performance.now() - from > 4) zero += performance.now() - from;
        if (phase === "play") {
          if (id === 0x18) continue; // answered as the server's own arrive
          if (id === 0x00) packet = Buffer.concat([Buffer.from([0]), varint(teleport)]);
          if (id === 0x16) throw new Error("a socket round cannot strike or use an entity: its id would need finding");
          if (id === 0x0e) packet = staleClick(packet);
          if ((id === 0x0d || id === 0x0e || id === 0x0f) && packet[1]) packet[1] = windows[theirs.indexOf(packet[1])] ?? packet[1];
        }
        out.push({ at: stamp(), kind: "C", rest: packet.toString("hex") });
        wire.send(packet);
        if (phase === "login" && id === 3) phase = "configuration";
        else if (phase === "configuration" && id === 3) phase = "play";
      }
    }
    commands.close();
    socket.destroy();
    return { lines: out, died: failed };
  } catch (e) {
    return { lines: out, died: (e as Error).message };
  } finally {
    server.kill("SIGKILL");
  }
}

/** A click that says it saw an old state of the window, so the server owes the whole window as it stands. */
export function staleClick(packet: Buffer): Buffer {
  const [, end] = readVarint(packet, 2)!;
  return Buffer.concat([packet.subarray(0, 2), varint(32767), packet.subarray(end)]);
}
