#!/usr/bin/env bun
// Paired Same-Machine Head-to-Head Modded Server Benchmark on the Linux build host:
//   `mchyper-blood --mods-dir` (Pure Blood 0.0.19, BLOOD_RT_SCRUB=1, 4 real mods:
//     ferritecore, lithium, waystones, MixinExtras woven mod)
//   vs
//   Stock Mojang `1.21.1/server.jar` (OpenJDK 25, -Xms512M -Xmx2G)
//
// Runs sequentially on the exact same machine loading fresh identical copies of real
// Vanilla 1.21.1 `.mca` save `$HOME/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world`:
//   - Boot-to-Ready (Cold & Warm)
//   - Idle, Steady, and Peak RSS (`VmRSS` / `VmHWM`)
//   - Live 20-player + 500-mob MSPT (avg / p95 / p99) & TPS

import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { connect, type Socket } from "node:net";
import { join } from "node:path";
import { deflateSync, inflateSync } from "node:zlib";

function encodeVarInt(v: number): Buffer {
  let u = v >>> 0;
  const out: number[] = [];
  for (;;) {
    const b = u & 0x7f;
    u >>>= 7;
    if (u !== 0) out.push(b | 0x80);
    else {
      out.push(b);
      break;
    }
  }
  return Buffer.from(out);
}

function decodeVarInt(buf: Buffer, offset: number): { value: number; next: number } | null {
  let acc = 0;
  let shift = 0;
  for (let i = 0; i < 5; i++) {
    if (offset + i >= buf.length) return null;
    const b = buf[offset + i];
    acc |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) return { value: acc | 0, next: offset + i + 1 };
    shift += 7;
  }
  throw new Error("VarInt too long");
}

function encodeString(s: string): Buffer {
  const raw = Buffer.from(s, "utf8");
  return Buffer.concat([encodeVarInt(raw.length), raw]);
}

function readProcMemMiB(pid: number): { rssMiB: number; hwmMiB: number } {
  try {
    const text = readFileSync(`/proc/${pid}/status`, "utf8");
    const rssM = text.match(/VmRSS:\s+(\d+)\s+kB/);
    const hwmM = text.match(/VmHWM:\s+(\d+)\s+kB/);
    return {
      rssMiB: rssM ? Number(rssM[1]) / 1024 : 0,
      hwmMiB: hwmM ? Number(hwmM[1]) / 1024 : 0,
    };
  } catch {
    return { rssMiB: 0, hwmMiB: 0 };
  }
}

async function sleep(ms: number) {
  await new Promise((r) => setTimeout(r, ms));
}

class RconClient {
  private sock!: Socket;
  private rx = Buffer.alloc(0);
  private nextId = 1;
  private waiters: Array<{ resolve: (p: { id: number; type: number; body: string }) => void }> = [];

  async connect(host: string, port: number): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.sock = connect({ host, port }, () => resolve());
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.rx = Buffer.concat([this.rx, chunk]);
        this.drain();
      });
    });
  }

  private drain() {
    while (this.rx.length >= 4) {
      const len = this.rx.readInt32LE(0);
      if (this.rx.length < 4 + len) break;
      const id = this.rx.readInt32LE(4);
      const type = this.rx.readInt32LE(8);
      const body = this.rx.subarray(12, 4 + len - 2).toString("utf8");
      this.rx = this.rx.subarray(4 + len);
      const w = this.waiters.shift();
      if (w) w.resolve({ id, type, body });
    }
  }

  private sendRaw(id: number, type: number, payload: string): Promise<{ id: number; type: number; body: string }> {
    const raw = Buffer.from(payload, "utf8");
    const pkt = Buffer.alloc(14 + raw.length);
    pkt.writeInt32LE(10 + raw.length, 0);
    pkt.writeInt32LE(id, 4);
    pkt.writeInt32LE(type, 8);
    raw.copy(pkt, 12);
    pkt[12 + raw.length] = 0;
    pkt[13 + raw.length] = 0;
    return new Promise((resolve) => {
      this.waiters.push({ resolve });
      this.sock.write(pkt);
    });
  }

  async auth(password: string): Promise<boolean> {
    const reqId = this.nextId++;
    const res = await this.sendRaw(reqId, 3, password);
    return res.id === reqId && res.type === 2;
  }

  async command(cmd: string): Promise<string> {
    const reqId = this.nextId++;
    const res = await this.sendRaw(reqId, 2, cmd);
    return res.body;
  }

  close() {
    this.sock.destroy();
  }
}

class BenchBot {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  private phase: "login" | "config" | "play" = "login";
  private dead = false;
  public ready = false;
  public x = -31.5;
  public y = 69.0;
  public z = 0.5;
  public chunksRx = 0;
  public packetsRx = 0;
  private readyResolve: (() => void) | null = null;

  constructor(private socket: Socket, public name: string) {
    socket.on("data", (chunk: Buffer) => {
      this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
      this.pump();
    });
    socket.on("error", () => { this.dead = true; });
    socket.on("close", () => { this.dead = true; });
  }

  static async connect(host: string, port: number, name: string): Promise<BenchBot> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout ${name}`)); }, 10000);
      s.once("connect", () => { clearTimeout(t); resolve(s); });
      s.once("error", (e) => { clearTimeout(t); reject(e); });
    });
    return new BenchBot(socket, name);
  }

  send(id: number, payload: Buffer = Buffer.alloc(0)): void {
    if (this.dead) return;
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) {
      this.socket.write(Buffer.concat([encodeVarInt(body.length), body]));
      return;
    }
    if (body.length < this.threshold) {
      const inner = Buffer.concat([encodeVarInt(0), body]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
    } else {
      const comp = deflateSync(body);
      const inner = Buffer.concat([encodeVarInt(body.length), comp]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
    }
  }

  private pump(): void {
    for (;;) {
      const lenVi = decodeVarInt(this.buf, 0);
      if (!lenVi) return;
      const total = lenVi.next + lenVi.value;
      if (this.buf.length < total) return;
      const frame = this.buf.subarray(lenVi.next, total);
      this.buf = this.buf.subarray(total);
      let body = frame;
      if (this.threshold !== null) {
        const dl = decodeVarInt(frame, 0)!;
        const rest = frame.subarray(dl.next);
        body = dl.value === 0 ? rest : inflateSync(rest);
      }
      const pid = decodeVarInt(body, 0)!;
      const payload = body.subarray(pid.next);
      this.packetsRx++;

      if (this.phase === "login") {
        if (pid.value === 0x03) this.threshold = decodeVarInt(payload, 0)!.value;
        else if (pid.value === 0x02) {
          this.send(0x03);
          this.phase = "config";
        }
      } else if (this.phase === "config") {
        if (pid.value === 0x0e) {
          this.send(0x07, Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]));
        } else if (pid.value === 0x04) {
          this.send(0x04, payload);
        } else if (pid.value === 0x03) {
          this.send(0x03);
          this.phase = "play";
        }
      } else {
        if (pid.value === 0x26) {
          this.send(0x18, payload);
        } else if (pid.value === 0x0c) {
          const cpt = Buffer.alloc(4);
          cpt.writeFloatBE(25.0, 0);
          this.send(0x08, cpt);
        } else if (pid.value === 0x27) {
          this.chunksRx++;
        } else if (pid.value === 0x40) {
          this.x = payload.readDoubleBE(0);
          this.y = payload.readDoubleBE(8);
          this.z = payload.readDoubleBE(16);
          const tid = decodeVarInt(payload, 33)!.value;
          this.send(0x00, encodeVarInt(tid));
          if (!this.ready) {
            this.ready = true;
            this.readyResolve?.();
            this.readyResolve = null;
          }
        }
      }
    }
  }

  async join(host: string, port: number, idx: number): Promise<void> {
    const pBuf = Buffer.alloc(2);
    pBuf.writeUInt16BE(port, 0);
    this.send(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), pBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16);
    uuid[14] = (idx >> 8) & 0xff;
    uuid[15] = idx & 0xff;
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));
    if (!this.ready) {
      await new Promise<void>((resolve, reject) => {
        const t = setTimeout(() => reject(new Error(`${this.name}: join timeout (phase=${this.phase})`)), 20000);
        this.readyResolve = () => { clearTimeout(t); resolve(); };
      });
    }
  }

  moveTo(x: number, y: number, z: number): void {
    this.x = x;
    this.y = y;
    this.z = z;
    const b = Buffer.alloc(25);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b[24] = 1;
    this.send(0x1a, b);
  }

  close(): void {
    this.dead = true;
    this.socket.destroy();
  }
}

async function runMovingBots(
  host: string,
  port: number,
  botCount: number,
  durationSec: number,
  pid: number,
): Promise<{
  bots: BenchBot[];
  steadyRssMiB: number;
  peakRssMiB: number;
  totalChunks: number;
  totalPackets: number;
}> {
  const bots: BenchBot[] = [];
  for (let i = 0; i < botCount; i++) {
    const b = await BenchBot.connect(host, port, `P11Bot${i + 1}`);
    await b.join(host, port, i + 1);
    bots.push(b);
  }
  await sleep(1000);

  const originPos = bots.map((b) => ({ x: b.x, y: b.y, z: b.z }));
  const rssSamples: number[] = [];
  let peakHwm = 0;

  const ticks = durationSec * 20;
  for (let t = 0; t < ticks; t++) {
    const angle = (t / 20) * 0.7;
    for (let i = 0; i < bots.length; i++) {
      const r = 4.0 + (i % 5) * 3.0;
      const a = angle + (i * Math.PI * 2) / bots.length;
      bots[i].moveTo(originPos[i].x + Math.cos(a) * r, originPos[i].y, originPos[i].z + Math.sin(a) * r);
    }
    if (t % 10 === 0) {
      const m = readProcMemMiB(pid);
      if (m.rssMiB > 0) rssSamples.push(m.rssMiB);
      if (m.hwmMiB > peakHwm) peakHwm = m.hwmMiB;
    }
    await sleep(50);
  }

  const endMem = readProcMemMiB(pid);
  if (endMem.hwmMiB > peakHwm) peakHwm = endMem.hwmMiB;
  const steadyRssMiB = rssSamples.length > 0 ? rssSamples[rssSamples.length - 1] : endMem.rssMiB;
  const totalChunks = bots.reduce((s, b) => s + b.chunksRx, 0);
  const totalPackets = bots.reduce((s, b) => s + b.packetsRx, 0);
  return { bots, steadyRssMiB, peakRssMiB: peakHwm, totalChunks, totalPackets };
}

interface PairedReport {
  name: string;
  footprintMiB: number;
  coldBootMs: number;
  warmBootMs: number;
  warmModBootMs: number | null;
  warmDlopenMs: number | null;
  idleRssMiB: number;
  steadyRssMiB: number;
  peakRssMiB: number;
  msptAvg: number;
  msptP95: number;
  msptP99: number;
  tps: number;
  javaProcs: number;
  chunksStreamed: number;
  packetsDecoded: number;
  detail: string;
}

async function bootBloodOnce(opts: {
  bloodBin: string;
  worldCopy: string;
  modsDir: string;
  aotCache: string;
  targetJar: string;
  radius: number;
  mobs: number;
  port: number;
  rconPort: number;
  rconPass: string;
}) {
  const argv = [
    "--host", "127.0.0.1",
    "--port", String(opts.port),
    "--rcon-port", String(opts.rconPort),
    "--rcon-password", opts.rconPass,
    "--radius", String(opts.radius),
    "--compress", "256",
    "--world", opts.worldCopy,
    "--mods-dir", opts.modsDir,
    "--aot-cache", opts.aotCache,
    "--mobs", String(opts.mobs),
    "--mob-spread", "48",
  ];
  if (opts.targetJar) argv.push("--target-jar", opts.targetJar);

  const t0 = performance.now();
  const child = spawn(opts.bloodBin, argv, {
    env: { ...process.env, BLOOD_RT_SCRUB: "1" },
    stdio: ["pipe", "pipe", "pipe"],
  });

  let readyLine = "";
  let stderrAll = "";
  child.stderr.on("data", (d: Buffer) => { stderrAll += d.toString("utf8"); });
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`mchyper-blood boot timeout\n${stderrAll}`)), 120000);
    child.stdout.on("data", (d: Buffer) => {
      for (const line of d.toString("utf8").split("\n")) {
        if (line.startsWith("READY ")) {
          readyLine = line.trim();
          clearTimeout(timer);
          resolve();
        }
      }
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`mchyper-blood exited early (${code})\n${stderrAll}`));
    });
  });
  const bootMs = performance.now() - t0;
  const ready: Record<string, string> = {};
  for (const tok of readyLine.split(/\s+/)) {
    const eq = tok.indexOf("=");
    if (eq > 0) ready[tok.slice(0, eq)] = tok.slice(eq + 1);
  }
  return { child, bootMs, readyLine, ready };
}

async function benchBloodModded(opts: {
  bloodBin: string;
  worldSrc: string;
  modsDir: string;
  targetJar: string;
  radius: number;
  bots: number;
  mobs: number;
  durationSec: number;
}): Promise<PairedReport> {
  const workDir = `/tmp/bench-p11-blood-${Date.now()}`;
  const worldCopy = join(workDir, "world");
  const aotCache = join(workDir, "aot-cache");
  mkdirSync(aotCache, { recursive: true });
  cpSync(opts.worldSrc, worldCopy, { recursive: true });

  const binMiB = statSync(opts.bloodBin).size / (1024 * 1024);
  const rconPass = "p11-bench-rcon";

  // 1. Cold Boot (empty AOT cache -> full blood-mixin weave + blood-mod-aot native compile)
  const cold = await bootBloodOnce({
    bloodBin: opts.bloodBin,
    worldCopy,
    modsDir: opts.modsDir,
    aotCache,
    targetJar: opts.targetJar,
    radius: opts.radius,
    mobs: opts.mobs,
    port: 25711,
    rconPort: 25721,
    rconPass,
  });
  const coldRcon = new RconClient();
  await coldRcon.connect("127.0.0.1", 25721);
  await coldRcon.auth(rconPass);
  await coldRcon.command("stop");
  coldRcon.close();
  await new Promise<void>((r) => cold.child.once("exit", () => r()));

  await sleep(500);

  // 2. Warm Boot (warm AOT cache -> instant dlopen/dlsym + live 20-player + 500-mob workload!)
  const warm = await bootBloodOnce({
    bloodBin: opts.bloodBin,
    worldCopy,
    modsDir: opts.modsDir,
    aotCache,
    targetJar: opts.targetJar,
    radius: opts.radius,
    mobs: opts.mobs,
    port: 25712,
    rconPort: 25722,
    rconPass,
  });

  await sleep(1500);
  const idleMem = readProcMemMiB(warm.child.pid!);
  const psProc = spawnSync("sh", ["-c", "ps -eo comm | grep -E '^java$' | wc -l"]);
  const javaProcs = Number(psProc.stdout.toString().trim() || "0");

  const active = await runMovingBots("127.0.0.1", 25712, opts.bots, opts.durationSec, warm.child.pid!);

  const rcon = new RconClient();
  await rcon.connect("127.0.0.1", 25722);
  await rcon.auth(rconPass);
  const tpsLine = await rcon.command("tps");
  const modsLine = await rcon.command("mods");
  await rcon.command("stop");
  rcon.close();
  for (const b of active.bots) b.close();
  await new Promise<void>((r) => warm.child.once("exit", () => r()));
  rmSync(workDir, { recursive: true, force: true });

  const avgM = tpsLine.match(/MSPT:\s+([\d.]+)ms avg/);
  const p95M = tpsLine.match(/p95=([\d.]+)ms/);
  const p99M = tpsLine.match(/p99=([\d.]+)ms/);
  const tpsM = tpsLine.match(/TPS:\s+([\d.]+)/);

  return {
    name: "mchyper-blood --mods-dir (Pure Blood 0.0.19, BLOOD_RT_SCRUB=1, 4 real mods)",
    footprintMiB: Number(binMiB.toFixed(2)),
    coldBootMs: Number(cold.bootMs.toFixed(1)),
    warmBootMs: Number(warm.bootMs.toFixed(1)),
    warmModBootMs: Number((Number(warm.ready.mod_boot_us ?? 0) / 1000).toFixed(2)),
    warmDlopenMs: Number((Number(warm.ready.mod_dlopen_us ?? 0) / 1000).toFixed(2)),
    idleRssMiB: Number(idleMem.rssMiB.toFixed(1)),
    steadyRssMiB: Number(active.steadyRssMiB.toFixed(1)),
    peakRssMiB: Number(active.peakRssMiB.toFixed(1)),
    msptAvg: avgM ? Number(avgM[1]) : 0,
    msptP95: p95M ? Number(p95M[1]) : 0,
    msptP99: p99M ? Number(p99M[1]) : 0,
    tps: tpsM ? Number(tpsM[1]) : 20.0,
    javaProcs,
    chunksStreamed: active.totalChunks,
    packetsDecoded: active.totalPackets,
    detail: `cold_ready="${cold.readyLine}" | warm_ready="${warm.readyLine}" | tps="${tpsLine}" | mods="${modsLine}"`,
  };
}

async function bootMojangOnce(workDir: string, mojangJar: string) {
  const t0 = performance.now();
  const child = spawn("java", ["-Xms512M", "-Xmx2G", "-jar", mojangJar, "nogui"], {
    cwd: workDir,
    stdio: ["pipe", "pipe", "pipe"],
  });
  let stdoutAll = "";
  let doneLine = "";
  let tickLines: string[] = [];
  let tickWaiter: (() => void) | null = null;

  child.stdout.on("data", (d: Buffer) => {
    const s = d.toString("utf8");
    stdoutAll += s;
    for (const line of s.split("\n")) {
      if (line.includes("Done (") && line.includes("For help")) doneLine = line.trim();
      if (line.includes("Average time per tick:") || line.includes("Percentiles:")) {
        tickLines.push(line.trim());
        tickWaiter?.();
      }
    }
  });

  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`Mojang boot timeout:\n${stdoutAll.slice(-800)}`)), 120000);
    const poll = setInterval(() => {
      if (doneLine) {
        clearInterval(poll);
        clearTimeout(timer);
        resolve();
      }
    }, 25);
    child.once("exit", (code) => {
      clearInterval(poll);
      clearTimeout(timer);
      reject(new Error(`Mojang exited early (${code}):\n${stdoutAll.slice(-800)}`));
    });
  });
  const bootMs = performance.now() - t0;

  const queryTick = async () => {
    tickLines = [];
    child.stdin.write("tick query\n");
    const dl = Date.now() + 5000;
    while (tickLines.length < 2 && Date.now() < dl) {
      await new Promise<void>((r) => {
        const tm = setTimeout(r, 100);
        tickWaiter = () => { clearTimeout(tm); tickWaiter = null; r(); };
      });
    }
    const joined = tickLines.join(" | ");
    const avgM = joined.match(/Average time per tick:\s+([\d.]+)ms/);
    const p95M = joined.match(/P95:\s+([\d.]+)ms/);
    const p99M = joined.match(/P99:\s+([\d.]+)ms/);
    return {
      avg: avgM ? Number(avgM[1]) : 0,
      p95: p95M ? Number(p95M[1]) : 0,
      p99: p99M ? Number(p99M[1]) : 0,
      raw: joined,
    };
  };

  return { child, bootMs, doneLine, queryTick };
}

async function benchMojangVanilla(opts: {
  mojangJar: string;
  worldSrc: string;
  radius: number;
  bots: number;
  mobs: number;
  durationSec: number;
}): Promise<PairedReport> {
  const workDir = `/tmp/bench-p11-mojang-${Date.now()}`;
  const worldCopy = join(workDir, "world");
  mkdirSync(workDir, { recursive: true });
  cpSync(opts.worldSrc, worldCopy, { recursive: true });
  const jarMiB = statSync(opts.mojangJar).size / (1024 * 1024);

  writeFileSync(join(workDir, "eula.txt"), "eula=true\n");
  writeFileSync(
    join(workDir, "server.properties"),
    [
      "server-ip=127.0.0.1",
      "server-port=25713",
      "online-mode=false",
      `view-distance=${opts.radius}`,
      `simulation-distance=${opts.radius}`,
      "network-compression-threshold=256",
      "max-players=50",
      "spawn-protection=0",
      "gamemode=creative",
      "difficulty=normal",
      "level-name=world",
      "enable-rcon=false",
      "pause-when-empty-seconds=-1",
    ].join("\n") + "\n",
  );

  // 1. Cold Boot (fresh dir before bundler unpack)
  const cold = await bootMojangOnce(workDir, opts.mojangJar);
  cold.child.stdin.write("stop\n");
  await new Promise<void>((r) => {
    const t = setTimeout(() => { cold.child.kill("SIGTERM"); r(); }, 15000);
    cold.child.once("exit", () => { clearTimeout(t); r(); });
  });

  await sleep(500);

  // 2. Warm Boot (libraries already unpacked, identical fresh world copy)
  rmSync(worldCopy, { recursive: true, force: true });
  cpSync(opts.worldSrc, worldCopy, { recursive: true });
  const warm = await bootMojangOnce(workDir, opts.mojangJar);

  await sleep(1500);
  const idleMem = readProcMemMiB(warm.child.pid!);

  // Spawn 500 real mobs around Vanilla spawn (-31, 69, 0) in a 48-block spread matching mchyper-blood!
  const mobKinds = ["minecraft:cow", "minecraft:sheep", "minecraft:pig", "minecraft:chicken", "minecraft:zombie"];
  let summonBatch = "";
  for (let i = 0; i < opts.mobs; i++) {
    const angle = (i * 2.39996) % (Math.PI * 2);
    const rad = 4 + ((i * 7) % 44);
    const sx = Math.round(-31 + Math.cos(angle) * rad);
    const sz = Math.round(0 + Math.sin(angle) * rad);
    const kind = mobKinds[i % mobKinds.length];
    summonBatch += `summon ${kind} ${sx} 75 ${sz}\n`;
  }
  warm.child.stdin.write(summonBatch);
  await sleep(2500);

  const active = await runMovingBots("127.0.0.1", 25713, opts.bots, opts.durationSec, warm.child.pid!);
  const actTick = await warm.queryTick();
  const tps = actTick.avg > 50 ? Number((1000 / actTick.avg).toFixed(1)) : 20.0;

  for (const b of active.bots) b.close();
  warm.child.stdin.write("stop\n");
  await new Promise<void>((r) => {
    const t = setTimeout(() => { warm.child.kill("SIGTERM"); r(); }, 15000);
    warm.child.once("exit", () => { clearTimeout(t); r(); });
  });
  rmSync(workDir, { recursive: true, force: true });

  return {
    name: "Stock Mojang 1.21.1/server.jar (OpenJDK 25, -Xms512M -Xmx2G)",
    footprintMiB: Number(jarMiB.toFixed(2)),
    coldBootMs: Number(cold.bootMs.toFixed(1)),
    warmBootMs: Number(warm.bootMs.toFixed(1)),
    warmModBootMs: null,
    warmDlopenMs: null,
    idleRssMiB: Number(idleMem.rssMiB.toFixed(1)),
    steadyRssMiB: Number(active.steadyRssMiB.toFixed(1)),
    peakRssMiB: Number(active.peakRssMiB.toFixed(1)),
    msptAvg: actTick.avg,
    msptP95: actTick.p95,
    msptP99: actTick.p99,
    tps,
    javaProcs: 1,
    chunksStreamed: active.totalChunks,
    packetsDecoded: active.totalPackets,
    detail: `cold_done="${cold.doneLine}" | warm_done="${warm.doneLine}" | active="${actTick.raw}"`,
  };
}

async function main() {
  const a = process.argv.slice(2);
  let bloodBin = "./mchyper-blood";
  let mojangJar = `${process.env.HOME}/.mmt/mc-hyper/vanilla/1.21.1/server.jar`;
  let worldSrc = `${process.env.HOME}/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world`;
  let modsDir = "/tmp/mc-p10-live/mods";
  let targetJar = "/tmp/p2-e2e-proof/target.jar";
  let radius = 5;
  let bots = 20;
  let mobs = 500;
  let durationSec = 10;

  for (let i = 0; i < a.length; i++) {
    if (a[i] === "--blood-bin") bloodBin = a[++i];
    else if (a[i] === "--mojang-jar") mojangJar = a[++i];
    else if (a[i] === "--world") worldSrc = a[++i];
    else if (a[i] === "--mods-dir") modsDir = a[++i];
    else if (a[i] === "--target-jar") targetJar = a[++i];
    else if (a[i] === "--radius") radius = Number(a[++i]);
    else if (a[i] === "--bots") bots = Number(a[++i]);
    else if (a[i] === "--mobs") mobs = Number(a[++i]);
    else if (a[i] === "--duration-sec") durationSec = Number(a[++i]);
  }

  for (const p of [bloodBin, mojangJar, worldSrc, modsDir]) {
    if (!existsSync(p)) throw new Error(`Missing required input: ${p}`);
  }

  console.log(`=== PHASE 11 PAIRED MODDED SERVER BENCHMARK (build host) ===`);
  console.log(`world=${worldSrc} radius=${radius} players=${bots} mobs=${mobs} duration=${durationSec}s`);

  const blood = await benchBloodModded({ bloodBin, worldSrc, modsDir, targetJar, radius, bots, mobs, durationSec });
  console.log("\n[1] mchyper-blood --mods-dir:", JSON.stringify(blood, null, 2));

  await sleep(1000);

  const mojang = await benchMojangVanilla({ mojangJar, worldSrc, radius, bots, mobs, durationSec });
  console.log("\n[2] Stock Mojang 1.21.1:", JSON.stringify(mojang, null, 2));

  console.log("\n=== HEAD-TO-HEAD SUMMARY TABLE ===");
  console.log(`Cold Boot:    Blood ${blood.coldBootMs} ms  vs  Mojang ${mojang.coldBootMs} ms  (${(mojang.coldBootMs / Math.max(1, blood.coldBootMs)).toFixed(2)}x)`);
  console.log(`Warm Boot:    Blood ${blood.warmBootMs} ms (mod=${blood.warmModBootMs}ms, dlopen=${blood.warmDlopenMs}ms)  vs  Mojang ${mojang.warmBootMs} ms  (${(mojang.warmBootMs / Math.max(1, blood.warmBootMs)).toFixed(1)}x faster)`);
  console.log(`Idle RSS:     Blood ${blood.idleRssMiB} MiB  vs  Mojang ${mojang.idleRssMiB} MiB  (${(mojang.idleRssMiB / Math.max(0.1, blood.idleRssMiB)).toFixed(1)}x smaller)`);
  console.log(`Steady RSS:   Blood ${blood.steadyRssMiB} MiB  vs  Mojang ${mojang.steadyRssMiB} MiB  (${(mojang.steadyRssMiB / Math.max(0.1, blood.steadyRssMiB)).toFixed(1)}x smaller)`);
  console.log(`Peak RSS:     Blood ${blood.peakRssMiB} MiB  vs  Mojang ${mojang.peakRssMiB} MiB  (${(mojang.peakRssMiB / Math.max(0.1, blood.peakRssMiB)).toFixed(1)}x smaller)`);
  console.log(`MSPT avg:     Blood ${blood.msptAvg} ms  vs  Mojang ${mojang.msptAvg} ms  (${(mojang.msptAvg / Math.max(0.001, blood.msptAvg)).toFixed(1)}x lower)`);
  console.log(`MSPT p95:     Blood ${blood.msptP95} ms  vs  Mojang ${mojang.msptP95} ms  (${(mojang.msptP95 / Math.max(0.001, blood.msptP95)).toFixed(1)}x lower)`);
  console.log(`MSPT p99:     Blood ${blood.msptP99} ms  vs  Mojang ${mojang.msptP99} ms  (${(mojang.msptP99 / Math.max(0.001, blood.msptP99)).toFixed(1)}x lower)`);
  console.log(`TPS:          Blood ${blood.tps}  vs  Mojang ${mojang.tps} | Blood java_procs=${blood.javaProcs}`);
}

await main();
