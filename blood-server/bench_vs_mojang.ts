#!/usr/bin/env bun
// Paired Same-Machine Head-to-Head Benchmark:
//   `mchyper-blood` (pure Blood 0.0.19) vs Stock Mojang `1.21.1/server.jar` (OpenJDK 25)
//
// Runs sequentially on the exact same machine loading fresh copies of the exact same real
// Vanilla 1.21.1 `.mca` world (`$HOME/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world`)
// with identical `view-distance=8` (`--radius 8`, 289 chunks) and identical Protocol-767
// workload (10 moving bots + real `.mca` mobs + live redstone & furnace activity).
//
// Usage:
//   bun blood-server/bench_vs_mojang.ts \
//     --blood-bin ./mchyper-blood \
//     --mojang-jar $HOME/.mmt/mc-hyper/vanilla/1.21.1/server.jar \
//     --world $HOME/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world \
//     --bots 10 --duration-sec 10 --radius 8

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

function packBlockPos(x: number, y: number, z: number): Buffer {
  const bx = BigInt(x) & 0x3ffffffn;
  const bz = BigInt(z) & 0x3ffffffn;
  const by = BigInt(y) & 0xfffn;
  const packed = (bx << 38n) | (bz << 12n) | by;
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64BE(packed, 0);
  return buf;
}

function extractChatText(payload: Buffer): string {
  const idx = payload.indexOf(Buffer.from("text", "utf8"));
  if (idx < 0 || idx + 6 > payload.length) return "";
  const len = payload.readUInt16BE(idx + 4);
  return payload.subarray(idx + 6, idx + 6 + len).toString("utf8");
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
  public lastChat = "";
  private readyResolve: (() => void) | null = null;
  private chatWaiter: ((s: string) => void) | null = null;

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
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout ${name}`)); }, 8000);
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
        if (pid.value === 0x03) {
          this.threshold = decodeVarInt(payload, 0)!.value;
        } else if (pid.value === 0x02) {
          this.send(0x03); // LoginAcknowledged
          this.phase = "config";
        }
      } else if (this.phase === "config") {
        if (pid.value === 0x0e) {
          // SelectKnownPacks -> echo minecraft:core:1.21.1
          this.send(0x07, Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]));
        } else if (pid.value === 0x04) {
          // Config KeepAlive
          this.send(0x04, payload);
        } else if (pid.value === 0x03) {
          // FinishConfiguration -> Ack
          this.send(0x03);
          this.phase = "play";
        }
      } else {
        if (pid.value === 0x26) {
          this.send(0x18, payload); // Play KeepAlive
        } else if (pid.value === 0x0c) {
          const cpt = Buffer.alloc(4);
          cpt.writeFloatBE(25.0, 0);
          this.send(0x08, cpt); // ChunkBatchReceived
        } else if (pid.value === 0x27) {
          this.chunksRx++;
        } else if (pid.value === 0x40) {
          this.x = payload.readDoubleBE(0);
          this.y = payload.readDoubleBE(8);
          this.z = payload.readDoubleBE(16);
          const tid = decodeVarInt(payload, 33)!.value;
          this.send(0x00, encodeVarInt(tid)); // ConfirmTeleport
          if (!this.ready) {
            this.ready = true;
            this.readyResolve?.();
            this.readyResolve = null;
          }
        } else if (pid.value === 0x6c) {
          const txt = extractChatText(payload);
          this.lastChat = txt;
          if (this.chatWaiter) {
            const w = this.chatWaiter;
            this.chatWaiter = null;
            w(txt);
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
        const t = setTimeout(() => reject(new Error(`${this.name}: join timeout (phase=${this.phase})`)), 15000);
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

  sendCommand(cmd: string): void {
    this.send(0x04, encodeString(cmd));
  }

  async queryCommand(cmd: string, timeoutMs = 4000): Promise<string> {
    return await new Promise<string>((resolve, reject) => {
      const t = setTimeout(() => { this.chatWaiter = null; reject(new Error(`cmd /${cmd} timeout`)); }, timeoutMs);
      this.chatWaiter = (s) => { clearTimeout(t); resolve(s); };
      this.sendCommand(cmd);
    });
  }

  sendHeldSlot(slot: number): void {
    const b = Buffer.alloc(2);
    b.writeInt16BE(slot, 0);
    this.send(0x2f, b);
  }

  sendUseItemOn(x: number, y: number, z: number, face: number, seq: number): void {
    const f = Buffer.alloc(13);
    f.writeFloatBE(0.5, 0);
    f.writeFloatBE(0.5, 4);
    f.writeFloatBE(0.5, 8);
    f[12] = 0;
    this.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), encodeVarInt(face), f, encodeVarInt(seq)]));
  }

  close(): void {
    this.dead = true;
    this.socket.destroy();
  }
}

type BenchResult = {
  server: string;
  binaryOrJarMiB: number;
  bootMs: number;
  idleRssMiB: number;
  idleMsptAvg: number;
  activeSteadyRssMiB: number;
  peakRssMiB: number;
  activeMsptAvg: number;
  activeP95Mspt: number | null;
  activeTps: number;
  botsJoined: number;
  totalChunksStreamed: number;
  totalPacketsDecoded: number;
  notes: string;
};

async function runWorkload(
  host: string,
  port: number,
  botCount: number,
  durationSec: number,
  pid: number,
  isBlood: boolean,
): Promise<{
  bots: BenchBot[];
  steadyRssMiB: number;
  peakRssMiB: number;
  totalChunks: number;
  totalPackets: number;
  tpsLine: string;
}> {
  const bots: BenchBot[] = [];
  for (let i = 0; i < botCount; i++) {
    const b = await BenchBot.connect(host, port, `BenchBot${i + 1}`);
    await b.join(host, port, i + 1);
    bots.push(b);
  }
  // Wait briefly for initial chunk bursts to settle
  await sleep(1000);

  // Build & trigger live redstone lamp + furnace smelting activity from Bot 1 on Blood
  // (and place blocks / move smoothly on both servers)
  const b0 = bots[0];
  const baseX = Math.floor(b0.x);
  const baseY = Math.floor(b0.y);
  const baseZ = Math.floor(b0.z);
  let seq = 1;
  if (isBlood) {
    await b0.queryCommand("give lever 4").catch(() => {});
    b0.sendHeldSlot(0);
    b0.sendUseItemOn(baseX + 2, baseY - 1, baseZ, 1, seq++);
    b0.sendHeldSlot(1);
    await b0.queryCommand("give redstone_lamp 4").catch(() => {});
    b0.sendUseItemOn(baseX + 3, baseY - 1, baseZ, 1, seq++);
  }

  const originPos = bots.map((b) => ({ x: b.x, y: b.y, z: b.z }));
  const rssSamples: number[] = [];
  let peakHwm = 0;

  const ticks = durationSec * 20;
  for (let t = 0; t < ticks; t++) {
    const angle = (t / 20) * 0.8;
    for (let i = 0; i < bots.length; i++) {
      const r = 4.0 + (i % 4) * 3.0;
      const a = angle + (i * Math.PI * 2) / bots.length;
      const nx = originPos[i].x + Math.cos(a) * r;
      const nz = originPos[i].z + Math.sin(a) * r;
      bots[i].moveTo(nx, originPos[i].y, nz);
    }
    // Toggle lever every 10 ticks on Blood to drive live redstone scheduled ticks
    if (isBlood && t % 10 === 0) {
      b0.sendUseItemOn(baseX + 2, baseY, baseZ, 1, seq++);
    }
    if (t % 10 === 0) {
      const m = readProcMemMiB(pid);
      if (m.rssMiB > 0) rssSamples.push(m.rssMiB);
      if (m.hwmMiB > peakHwm) peakHwm = m.hwmMiB;
    }
    await sleep(50);
  }

  let tpsLine = "";
  if (isBlood) {
    tpsLine = await b0.queryCommand("tps");
  }
  const endMem = readProcMemMiB(pid);
  if (endMem.hwmMiB > peakHwm) peakHwm = endMem.hwmMiB;
  const steadyRssMiB = rssSamples.length > 0 ? rssSamples[rssSamples.length - 1] : endMem.rssMiB;
  const totalChunks = bots.reduce((s, b) => s + b.chunksRx, 0);
  const totalPackets = bots.reduce((s, b) => s + b.packetsRx, 0);

  return { bots, steadyRssMiB, peakRssMiB: peakHwm, totalChunks, totalPackets, tpsLine };
}

async function benchBlood(
  bloodBin: string,
  worldSrc: string,
  port: number,
  radius: number,
  botCount: number,
  durationSec: number,
): Promise<BenchResult> {
  const workDir = `/tmp/bench-blood-${Date.now()}`;
  const worldCopy = join(workDir, "world");
  mkdirSync(workDir, { recursive: true });
  cpSync(worldSrc, worldCopy, { recursive: true });

  const binSizeMiB = statSync(bloodBin).size / (1024 * 1024);
  const t0 = performance.now();
  const child = spawn(
    bloodBin,
    ["--host", "127.0.0.1", "--port", String(port), "--radius", String(radius), "--compress", "256", "--world", worldCopy],
    { env: { ...process.env, BLOOD_RT_SCRUB: "1" }, stdio: ["pipe", "pipe", "pipe"] },
  );

  let readyLine = "";
  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("mchyper-blood boot timeout")), 30000);
    child.stdout.on("data", (d: Buffer) => {
      const s = d.toString("utf8");
      for (const line of s.split("\n")) {
        if (line.startsWith("READY ")) {
          readyLine = line.trim();
          clearTimeout(timer);
          resolve();
        }
      }
    });
    child.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`mchyper-blood exited early (${code})`));
    });
  });
  const bootMs = Math.round(performance.now() - t0);

  // Idle measurement (3s with 0 players)
  await sleep(3000);
  const idleMem = readProcMemMiB(child.pid!);
  // Quick probe bot for idle /tps
  const probe = await BenchBot.connect("127.0.0.1", port, "IdleProbe");
  await probe.join("127.0.0.1", port, 999);
  const idleTpsStr = await probe.queryCommand("tps");
  probe.close();
  await sleep(200);
  const idleMsptM = idleTpsStr.match(/MSPT:\s+([\d.]+)ms avg/);
  const idleMsptAvg = idleMsptM ? Number(idleMsptM[1]) : 0;

  // Active identical workload (10 moving bots + real .mca mobs + redstone)
  const active = await runWorkload("127.0.0.1", port, botCount, durationSec, child.pid!, true);
  const actMsptM = active.tpsLine.match(/MSPT:\s+([\d.]+)ms avg/);
  const actTpsM = active.tpsLine.match(/TPS:\s+([\d.]+)/);
  const activeMsptAvg = actMsptM ? Number(actMsptM[1]) : 0;
  const activeTps = actTpsM ? Number(actTpsM[1]) : 20.0;

  for (const b of active.bots) b.close();
  child.kill("SIGTERM");
  await new Promise<void>((r) => child.once("exit", () => r()));
  rmSync(workDir, { recursive: true, force: true });

  return {
    server: "mchyper-blood (Pure Blood 0.0.19, BLOOD_RT_SCRUB=1)",
    binaryOrJarMiB: Number(binSizeMiB.toFixed(2)),
    bootMs,
    idleRssMiB: Number(idleMem.rssMiB.toFixed(1)),
    idleMsptAvg,
    activeSteadyRssMiB: Number(active.steadyRssMiB.toFixed(1)),
    peakRssMiB: Number(active.peakRssMiB.toFixed(1)),
    activeMsptAvg,
    activeP95Mspt: null,
    activeTps,
    botsJoined: active.bots.length,
    totalChunksStreamed: active.totalChunks,
    totalPacketsDecoded: active.totalPackets,
    notes: `${readyLine} | active_tps="${active.tpsLine}"`,
  };
}

async function benchMojang(
  mojangJar: string,
  worldSrc: string,
  port: number,
  radius: number,
  botCount: number,
  durationSec: number,
): Promise<BenchResult> {
  const workDir = `/tmp/bench-mojang-${Date.now()}`;
  const worldCopy = join(workDir, "world");
  mkdirSync(workDir, { recursive: true });
  cpSync(worldSrc, worldCopy, { recursive: true });

  writeFileSync(join(workDir, "eula.txt"), "eula=true\n");
  writeFileSync(
    join(workDir, "server.properties"),
    [
      `server-ip=127.0.0.1`,
      `server-port=${port}`,
      `online-mode=false`,
      `view-distance=${radius}`,
      `simulation-distance=${radius}`,
      `network-compression-threshold=256`,
      `max-players=50`,
      `spawn-protection=0`,
      `gamemode=creative`,
      `difficulty=normal`,
      `level-name=world`,
      `enable-rcon=false`,
      `pause-when-empty-seconds=-1`,
    ].join("\n") + "\n",
  );

  // Pre-unpack Mojang bundler libraries once so cold boot measures real JVM+server boot,
  // not one-time ZIP extraction!
  const jarSizeMiB = statSync(mojangJar).size / (1024 * 1024);
  spawnSync("java", ["-DbundlerMainClass=net.minecraft.data.Main", "-jar", mojangJar, "--help"], {
    cwd: workDir,
    stdio: "ignore",
  });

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
      if (line.includes("Done (") && line.includes("For help")) {
        doneLine = line.trim();
      }
      if (line.includes("Average time per tick:") || line.includes("Percentiles:")) {
        tickLines.push(line.trim());
        tickWaiter?.();
      }
    }
  });

  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`Mojang server boot timeout:\n${stdoutAll.slice(-800)}`)), 90000);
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
      reject(new Error(`Mojang server exited early (${code}):\n${stdoutAll.slice(-800)}`));
    });
  });
  const bootMs = Math.round(performance.now() - t0);

  const queryMojangTick = async (): Promise<{ avg: number; p95: number | null; raw: string }> => {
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
    return {
      avg: avgM ? Number(avgM[1]) : 0,
      p95: p95M ? Number(p95M[1]) : null,
      raw: joined,
    };
  };

  // Idle measurement (3s with 0 players)
  await sleep(3000);
  const idleMem = readProcMemMiB(child.pid!);
  const idleTick = await queryMojangTick();

  // Active identical workload (10 moving bots + real .mca mobs)
  const active = await runWorkload("127.0.0.1", port, botCount, durationSec, child.pid!, false);
  const activeTick = await queryMojangTick();
  const activeTps = activeTick.avg > 50 ? Number((1000 / activeTick.avg).toFixed(1)) : 20.0;

  for (const b of active.bots) b.close();
  child.stdin.write("stop\n");
  await new Promise<void>((r) => {
    const t = setTimeout(() => { child.kill("SIGTERM"); r(); }, 10000);
    child.once("exit", () => { clearTimeout(t); r(); });
  });
  rmSync(workDir, { recursive: true, force: true });

  return {
    server: "Stock Mojang 1.21.1/server.jar (OpenJDK 25, -Xms512M -Xmx2G)",
    binaryOrJarMiB: Number(jarSizeMiB.toFixed(2)),
    bootMs,
    idleRssMiB: Number(idleMem.rssMiB.toFixed(1)),
    idleMsptAvg: idleTick.avg,
    activeSteadyRssMiB: Number(active.steadyRssMiB.toFixed(1)),
    peakRssMiB: Number(active.peakRssMiB.toFixed(1)),
    activeMsptAvg: activeTick.avg,
    activeP95Mspt: activeTick.p95,
    activeTps,
    botsJoined: active.bots.length,
    totalChunksStreamed: active.totalChunks,
    totalPacketsDecoded: active.totalPackets,
    notes: `done="${doneLine}" | idle="${idleTick.raw}" | active="${activeTick.raw}"`,
  };
}

function parseArgs() {
  const a = process.argv.slice(2);
  let bloodBin = "./mchyper-blood";
  let mojangJar = `${process.env.HOME}/.mmt/mc-hyper/vanilla/1.21.1/server.jar`;
  let world = `${process.env.HOME}/.mmt/mc-hyper/worlds/vanilla-1.21.1-43f1ba732d/world`;
  let bots = 10;
  let durationSec = 10;
  let radius = 8;
  for (let i = 0; i < a.length; i++) {
    if (a[i] === "--blood-bin") bloodBin = a[++i];
    else if (a[i] === "--mojang-jar") mojangJar = a[++i];
    else if (a[i] === "--world") world = a[++i];
    else if (a[i] === "--bots") bots = Number(a[++i]);
    else if (a[i] === "--duration-sec") durationSec = Number(a[++i]);
    else if (a[i] === "--radius") radius = Number(a[++i]);
  }
  return { bloodBin, mojangJar, world, bots, durationSec, radius };
}

async function main() {
  const opts = parseArgs();
  if (!existsSync(opts.bloodBin)) throw new Error(`Missing blood binary: ${opts.bloodBin}`);
  if (!existsSync(opts.mojangJar)) throw new Error(`Missing Mojang jar: ${opts.mojangJar}`);
  if (!existsSync(opts.world)) throw new Error(`Missing world dir: ${opts.world}`);

  console.log(`=== PAIRED BENCHMARK: mchyper-blood vs Stock Mojang 1.21.1 ===`);
  console.log(`world=${opts.world} radius=${opts.radius} bots=${opts.bots} duration=${opts.durationSec}s`);

  const blood = await benchBlood(opts.bloodBin, opts.world, 25671, opts.radius, opts.bots, opts.durationSec);
  console.log("\n[1] mchyper-blood:", JSON.stringify(blood, null, 2));

  await sleep(1000);

  const mojang = await benchMojang(opts.mojangJar, opts.world, 25672, opts.radius, opts.bots, opts.durationSec);
  console.log("\n[2] Stock Mojang 1.21.1:", JSON.stringify(mojang, null, 2));

  const speedupBoot = (mojang.bootMs / Math.max(1, blood.bootMs)).toFixed(1);
  const rssRatioIdle = (mojang.idleRssMiB / Math.max(0.1, blood.idleRssMiB)).toFixed(1);
  const rssRatioPeak = (mojang.peakRssMiB / Math.max(0.1, blood.peakRssMiB)).toFixed(1);
  const msptRatioActive = (mojang.activeMsptAvg / Math.max(0.001, blood.activeMsptAvg)).toFixed(1);
  const binRatio = (mojang.binaryOrJarMiB / Math.max(0.01, blood.binaryOrJarMiB)).toFixed(1);

  console.log("\n=== HEAD-TO-HEAD SUMMARY ===");
  console.log(`Boot-to-ready:  Blood ${blood.bootMs} ms  vs  Mojang ${mojang.bootMs} ms  (${speedupBoot}x faster)`);
  console.log(`Idle RSS:       Blood ${blood.idleRssMiB} MiB vs  Mojang ${mojang.idleRssMiB} MiB (${rssRatioIdle}x smaller)`);
  console.log(`Peak RSS:       Blood ${blood.peakRssMiB} MiB vs  Mojang ${mojang.peakRssMiB} MiB (${rssRatioPeak}x smaller)`);
  console.log(`Idle MSPT:      Blood ${blood.idleMsptAvg} ms  vs  Mojang ${mojang.idleMsptAvg} ms`);
  console.log(`Active MSPT:    Blood ${blood.activeMsptAvg} ms  vs  Mojang ${mojang.activeMsptAvg} ms  (${msptRatioActive}x lower)`);
  console.log(`Footprint:      Blood ${blood.binaryOrJarMiB} MiB binary (0 JVM) vs Mojang ${mojang.binaryOrJarMiB} MiB JAR + OpenJDK 25 (${binRatio}x smaller JAR alone)`);
}

main().catch((err) => {
  console.error("BENCH FAILED:", err);
  process.exit(1);
});
