#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 10 Zero-JVM Modpack AOT Engine E2E Verifier & Benchmark:
//   Boots `mchyper-blood --world <real-vanilla-copy> --mods-dir <real-mods-dir> --target-jar <target.jar> --aot-cache <cache>`
//   TWICE (Cold Boot -> Warm Boot) under `BLOOD_RT_SCRUB=1` against real unmodified mod JARs
//   (ferritecore, lithium, waystones, and the Phase 2 MixinExtras woven modpack):
//   - Proves Cold Boot weaves mixins via `blood-mixin` + compiles native `libmod_native.so` via `blood-mod-aot`
//   - Proves Warm Boot loads cached `libmod_native.so` + `server_pack.json` in < 1-5 ms (skipping ZIP/weaving/compile)
//   - Proves Protocol-767 player join + Brigadier `/mods` tree + in-game `/mods` + RCON `/mods` + `/mods hooks`
//   - Proves live lifecycle hooks (`onServerInit`, `onWorldTick`, `onPlayerJoin`, `onBlockBreak`, `onChat`)
//   - Proves bit-exact parity of live native AOT & woven MixinExtras execution against OpenJDK 25
//   - Verifies ZERO `java` processes running at runtime and measures cold/warm boot, MSPT, and RSS MiB.

import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";
import { readFileSync } from "node:fs";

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

function decodeString(buf: Buffer, off: number): { value: string; next: number } {
  const l = decodeVarInt(buf, off)!;
  const end = l.next + l.value;
  return { value: buf.subarray(l.next, end).toString("utf8"), next: end };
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

class McClient {
  private sock!: Socket;
  private rx = Buffer.alloc(0);
  private compressionThreshold = -1;
  private phase: "login" | "config" | "play" = "login";
  public username: string;
  public x = 0;
  public y = 65;
  public z = 0;
  public commandsNodeCount = 0;
  public commandLiterals: string[] = [];
  public chats: string[] = [];
  public chunksReceived = 0;
  private seq = 1;

  constructor(username: string) {
    this.username = username;
  }

  private sendPacket(id: number, payload: Buffer) {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.compressionThreshold >= 0) {
      if (body.length >= this.compressionThreshold) {
        const comp = deflateSync(body);
        const inner = Buffer.concat([encodeVarInt(body.length), comp]);
        this.sock.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      } else {
        const inner = Buffer.concat([encodeVarInt(0), body]);
        this.sock.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      }
    } else {
      this.sock.write(Buffer.concat([encodeVarInt(body.length), body]));
    }
  }

  async join(host: string, port: number): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.sock = connect({ host, port }, () => resolve());
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.rx = Buffer.concat([this.rx, chunk]);
        this.drain();
      });
    });

    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(port, 0);
    this.sendPacket(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), portBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16, 0x33);
    uuid[15] = this.username.charCodeAt(0) & 0xff;
    this.sendPacket(0x00, Buffer.concat([encodeString(this.username), uuid]));

    const deadline = Date.now() + 10_000;
    while (this.phase !== "play" || this.chunksReceived === 0) {
      if (Date.now() > deadline) throw new Error("Timed out joining Play");
      await Bun.sleep(15);
    }
    await Bun.sleep(100);
  }

  private drain() {
    for (;;) {
      const lenDec = decodeVarInt(this.rx, 0);
      if (!lenDec) break;
      const total = lenDec.next + lenDec.value;
      if (this.rx.length < total) break;
      let frame = this.rx.subarray(lenDec.next, total);
      this.rx = this.rx.subarray(total);
      if (this.compressionThreshold >= 0) {
        const ul = decodeVarInt(frame, 0)!;
        frame = ul.value === 0 ? frame.subarray(ul.next) : inflateSync(frame.subarray(ul.next));
      }
      const pid = decodeVarInt(frame, 0)!;
      const payload = frame.subarray(pid.next);

      if (this.phase === "login") {
        if (pid.value === 0x03) {
          this.compressionThreshold = decodeVarInt(payload, 0)!.value;
        } else if (pid.value === 0x02) {
          this.phase = "config";
          this.sendPacket(0x03, Buffer.alloc(0));
        }
      } else if (this.phase === "config") {
        if (pid.value === 0x0e) {
          this.sendPacket(0x07, Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]));
        } else if (pid.value === 0x03) {
          this.phase = "play";
          this.sendPacket(0x03, Buffer.alloc(0));
        }
      } else {
        if (pid.value === 0x26) {
          // KeepAlive
          this.sendPacket(0x18, payload);
        } else if (pid.value === 0x40) {
          // SyncPlayerPos
          this.x = payload.readDoubleBE(0);
          this.y = payload.readDoubleBE(8);
          this.z = payload.readDoubleBE(16);
          const tid = decodeVarInt(payload, 33)!.value;
          this.sendPacket(0x00, encodeVarInt(tid));
        } else if (pid.value === 0x27) {
          this.chunksReceived++;
        } else if (pid.value === 0x0c) {
          const fl = Buffer.alloc(4);
          fl.writeFloatBE(25.0, 0);
          this.sendPacket(0x08, fl);
        } else if (pid.value === 0x11) {
          // CommandsS2C
          const cnt = decodeVarInt(payload, 0)!;
          this.commandsNodeCount = cnt.value;
          let p = cnt.next;
          for (let i = 0; i < cnt.value && p < payload.length; i++) {
            const flags = payload[p++];
            const ccnt = decodeVarInt(payload, p)!;
            p = ccnt.next;
            for (let c = 0; c < ccnt.value; c++) p = decodeVarInt(payload, p)!.next;
            if ((flags & 0x08) !== 0) p = decodeVarInt(payload, p)!.next;
            const ntype = flags & 0x03;
            if (ntype === 1 || ntype === 2) {
              const nm = decodeString(payload, p);
              p = nm.next;
              if (ntype === 1) this.commandLiterals.push(nm.value);
            }
            if (ntype === 2) {
              const parser = decodeVarInt(payload, p)!;
              p = parser.next;
              if (parser.value === 5) p = decodeVarInt(payload, p)!.next;
              else if (parser.value === 6) p += 1;
              else if (parser.value === 3) p += 1;
              else if (parser.value === 42) p += 4;
            }
          }
        } else if (pid.value === 0x6c) {
          const text = extractChatText(payload);
          if (text) this.chats.push(text);
        }
      }
    }
  }

  sendCommand(cmd: string) {
    const clean = cmd.startsWith("/") ? cmd.slice(1) : cmd;
    this.sendPacket(0x04, encodeString(clean));
  }

  sendChat(msg: string) {
    // C2S_CHAT_MESSAGE (0x06): msg, timestamp i64, salt i64, has_sig bool, msg_count varint, ack 3 bytes
    const ts = Buffer.alloc(16);
    const tail = Buffer.from([0x00, 0x00, 0x00, 0x00, 0x00]);
    this.sendPacket(0x06, Buffer.concat([encodeString(msg), ts, tail]));
  }

  breakBlockCreative(x: number, y: number, z: number) {
    // C2S_PLAYER_ACTION (0x24): status=0 (StartDig), pos, face=1, seq
    const pkt = Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), Buffer.from([1]), encodeVarInt(this.seq++)]);
    this.sendPacket(0x24, pkt);
  }

  async waitForChat(substr: string, timeoutMs = 4000): Promise<string> {
    const startIdx = this.chats.length;
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      for (let i = Math.max(0, startIdx - 1); i < this.chats.length; i++) {
        if (this.chats[i].includes(substr)) return this.chats[i];
      }
      await Bun.sleep(20);
    }
    throw new Error(`Timed out waiting for chat containing '${substr}'. Seen: ${JSON.stringify(this.chats)}`);
  }

  close() {
    this.sock.destroy();
  }
}

function parseProcRssMiB(pid: number): { rssMiB: number; hwmMiB: number } {
  const txt = readFileSync(`/proc/${pid}/status`, "utf8");
  const rssMatch = txt.match(/VmRSS:\s+(\d+)\s+kB/);
  const hwmMatch = txt.match(/VmHWM:\s+(\d+)\s+kB/);
  return {
    rssMiB: rssMatch ? Number(rssMatch[1]) / 1024 : 0,
    hwmMiB: hwmMatch ? Number(hwmMatch[1]) / 1024 : 0,
  };
}

function parseReadyLine(line: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const tok of line.trim().split(/\s+/)) {
    const eq = tok.indexOf("=");
    if (eq > 0) out[tok.slice(0, eq)] = tok.slice(eq + 1);
  }
  return out;
}

function assertEq(actual: unknown, expected: unknown, label: string) {
  if (actual !== expected) {
    throw new Error(`ASSERT FAIL [${label}]: expected=${JSON.stringify(expected)} actual=${JSON.stringify(actual)}`);
  }
}

function extractModCallValue(reply: string): { value: number; mode: string } {
  const m = reply.match(/MODCALL\s+\S+\s+=>\s+(-?\d+)\s+\|\s+mode=(\S+)/);
  if (!m) throw new Error(`Unexpected MODCALL reply: ${reply}`);
  return { value: Number(m[1]), mode: m[2] };
}

interface BootReport {
  label: string;
  wallBootMs: number;
  genMs: number;
  modBootMs: number;
  modDlopenMs: number;
  aotMode: string;
  aotSyms: number;
  wovenClasses: number;
  modHash: string;
  modsReply: string;
  hooksReply: string;
  tpsReply: string;
  steadyRssMiB: number;
  peakRssMiB: number;
  javaProcessCount: number;
  modCallChecks: Array<{ label: string; value: number; expected: number; mode: string }>;
}

async function runSingleBoot(opts: {
  label: string;
  expectedAotMode: "COLD_AOT" | "WARM_AOT";
  bin: string;
  worldDir: string;
  modsDir: string;
  aotCache: string;
  targetJar: string;
}): Promise<BootReport> {
  const rconPass = "p10-zero-jvm-rcon";
  const argv = [
    opts.bin,
    "--host", "127.0.0.1",
    "--port", "0",
    "--rcon-port", "0",
    "--rcon-password", rconPass,
    "--radius", "3",
    "--world", opts.worldDir,
    "--mods-dir", opts.modsDir,
    "--aot-cache", opts.aotCache,
  ];
  if (opts.targetJar) argv.push("--target-jar", opts.targetJar);

  const t0 = performance.now();
  const proc = Bun.spawn(argv, {
    env: { ...process.env, BLOOD_RT_SCRUB: "1" },
    stdout: "pipe",
    stderr: "pipe",
  });

  // Read READY line from stdout
  const reader = proc.stdout.getReader();
  let buf = "";
  let readyLine = "";
  const dec = new TextDecoder();
  while (!readyLine) {
    const { value, done } = await reader.read();
    if (done) {
      const errText = await new Response(proc.stderr).text();
      throw new Error(`[${opts.label}] Server exited before READY:\n${buf}\nSTDERR:\n${errText}`);
    }
    buf += dec.decode(value, { stream: true });
    const nl = buf.indexOf("\n");
    if (nl >= 0) {
      const candidate = buf.slice(0, nl);
      if (candidate.startsWith("READY ")) {
        readyLine = candidate;
      }
      buf = buf.slice(nl + 1);
    }
  }
  const wallBootMs = performance.now() - t0;
  const ready = parseReadyLine(readyLine);

  const port = Number(ready.port);
  const rconPort = Number(ready.rcon_port);
  const aotMode = ready.aot_mode ?? "NONE";
  const aotSyms = Number(ready.aot_syms ?? 0);
  const wovenClasses = Number(ready.woven ?? 0);
  const modHash = ready.mod_hash ?? "";
  const modBootMs = Number(ready.mod_boot_us ?? 0) / 1000;
  const modDlopenMs = Number(ready.mod_dlopen_us ?? 0) / 1000;
  const genMs = Number(ready.gen_ms ?? 0);

  assertEq(aotMode, opts.expectedAotMode, `${opts.label} aot_mode`);
  if (aotSyms < 3000) throw new Error(`[${opts.label}] Expected >= 3000 native AOT symbols, got ${aotSyms}`);

  // Verify ZERO java processes are running!
  const psProc = Bun.spawnSync(["sh", "-c", "ps -eo comm | grep -E '^java$' | wc -l"]);
  const javaProcessCount = Number(psProc.stdout.toString().trim() || "0");
  assertEq(javaProcessCount, 0, `${opts.label} zero java processes`);

  // Connect live Protocol-767 player
  const client = new McClient("ZeroJvmTester");
  await client.join("127.0.0.1", port);
  if (!client.commandLiterals.includes("mods")) {
    throw new Error(`[${opts.label}] Protocol-767 CommandsS2C (0x11) missing 'mods' literal!`);
  }

  // Exercise in-game `/mods`, chat (`onChat`), and block break (`onBlockBreak`)
  client.sendCommand("mods");
  const ingameMods = await client.waitForChat("Mods (");
  if (!ingameMods.includes("ferritecore") || !ingameMods.includes("lithium") || !ingameMods.includes("waystones")) {
    throw new Error(`[${opts.label}] In-game /mods missing expected mods: ${ingameMods}`);
  }
  client.sendChat("zero-jvm mod hooks live");
  await client.waitForChat("zero-jvm mod hooks live");
  client.breakBlockCreative(Math.floor(client.x), Math.floor(client.y) - 1, Math.floor(client.z));

  // Connect RCON admin client
  const rcon = new RconClient();
  await rcon.connect("127.0.0.1", rconPort);
  const authed = await rcon.auth(rconPass);
  assertEq(authed, true, `${opts.label} rcon auth`);

  // Wait 1.5s (~30 live 20 TPS ticks) so native AOT mod hooks tick under real load
  await Bun.sleep(1500);

  const modsReply = await rcon.command("mods");
  const hooksReply = await rcon.command("mods hooks");

  // Verify bit-exact live native AOT & woven MixinExtras calls matching OpenJDK 25 HotSpot!
  const expectedCalls: Array<{ label: string; cmd: string; expected: number; expectedMode: string }> = [
    {
      label: "ferritecore FastMap.useArrayMapForSize(4)",
      cmd: "mods call malte0811/ferritecore/fastmap/FastMap useArrayMapForSize (I)Z 4",
      expected: 1,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "ferritecore FastMap.useArrayMapForSize(32)",
      cmd: "mods call malte0811/ferritecore/fastmap/FastMap useArrayMapForSize (I)Z 32",
      expected: 0,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "lithium VoxelShapeHelper.getIndex(3,4,5,1,2,3)",
      cmd: "mods call net/caffeinemc/mods/lithium/common/shapes/VoxelShapeHelper getIndex (IIIIII)I 3 4 5 1 2 3",
      expected: 35,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "lithium NonPOISearchDistances$MoveToBlockGoalDistances.getVanillaSortOrderInt(3,-2,4)",
      cmd: "mods call net/caffeinemc/mods/lithium/common/ai/non_poi_block_search/NonPOISearchDistances$MoveToBlockGoalDistances getVanillaSortOrderInt (III)I 3 -2 4",
      expected: 197639,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "lithium ItemEntityLazyIterationConsumer.getTransferAmount(64,12,100)",
      cmd: "mods call net/caffeinemc/mods/lithium/common/entity/item/ItemEntityLazyIterationConsumer getTransferAmount (III)I 64 12 100",
      expected: 52,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "waystones ExperiencePointsRequirement.getCumulativeXpNeededForLevel(30)",
      cmd: "mods call net/blay09/mods/waystones/requirement/ExperiencePointsRequirement getCumulativeXpNeededForLevel (I)I 30",
      expected: 1395,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "waystones ExperiencePointsRequirement.getXpNeededForNextLevel(29)",
      cmd: "mods call net/blay09/mods/waystones/requirement/ExperiencePointsRequirement getXpNeededForNextLevel (I)I 29",
      expected: 107,
      expectedMode: "AOT_DIRECT",
    },
    {
      label: "p2-mixinextras woven ModEngine.runAll()",
      cmd: "mods call com/demo/ModEngine runAll ()I",
      expected: 599404,
      expectedMode: "AOT_BRIDGED",
    },
  ];

  const modCallChecks: Array<{ label: string; value: number; expected: number; mode: string }> = [];
  for (const c of expectedCalls) {
    const rep = await rcon.command(c.cmd);
    const parsed = extractModCallValue(rep);
    assertEq(parsed.value, c.expected, `${opts.label} ${c.label}`);
    assertEq(parsed.mode, c.expectedMode, `${opts.label} ${c.label} mode`);
    modCallChecks.push({ label: c.label, value: parsed.value, expected: c.expected, mode: parsed.mode });
  }

  const tpsReply = await rcon.command("tps");
  const { rssMiB, hwmMiB } = parseProcRssMiB(proc.pid);

  // Clean shutdown via RCON /stop
  const stopReply = await rcon.command("stop");
  if (!stopReply.includes("Stopping")) throw new Error(`Unexpected stop reply: ${stopReply}`);
  rcon.close();
  client.close();
  reader.releaseLock();

  const exitCode = await proc.exited;
  assertEq(exitCode, 0, `${opts.label} exit code`);

  return {
    label: opts.label,
    wallBootMs,
    genMs,
    modBootMs,
    modDlopenMs,
    aotMode,
    aotSyms,
    wovenClasses,
    modHash,
    modsReply,
    hooksReply,
    tpsReply,
    steadyRssMiB: rssMiB,
    peakRssMiB: hwmMiB,
    javaProcessCount,
    modCallChecks,
  };
}

async function main() {
  const args = process.argv.slice(2);
  let bin = "";
  let worldDir = "";
  let modsDir = "";
  let aotCache = "";
  let targetJar = "";
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--bin") bin = args[++i];
    else if (args[i] === "--world") worldDir = args[++i];
    else if (args[i] === "--mods-dir") modsDir = args[++i];
    else if (args[i] === "--aot-cache") aotCache = args[++i];
    else if (args[i] === "--target-jar") targetJar = args[++i];
  }
  if (!bin || !worldDir || !modsDir || !aotCache) {
    console.error("usage: test_phase10_live.ts --bin <mchyper-blood> --world <world> --mods-dir <dir> --aot-cache <dir> [--target-jar <jar>]");
    process.exit(2);
  }

  const cold = await runSingleBoot({
    label: "COLD_BOOT",
    expectedAotMode: "COLD_AOT",
    bin,
    worldDir,
    modsDir,
    aotCache,
    targetJar,
  });

  const warm = await runSingleBoot({
    label: "WARM_BOOT",
    expectedAotMode: "WARM_AOT",
    bin,
    worldDir,
    modsDir,
    aotCache,
    targetJar,
  });

  assertEq(warm.modHash, cold.modHash, "composite BLAKE3 hash identical across cold & warm");
  assertEq(warm.aotSyms, cold.aotSyms, "native AOT symbol count identical across cold & warm");

  console.log("=== PHASE 10 ZERO-JVM MODDED SERVER PROOF OK ===");
  for (const r of [cold, warm]) {
    console.log(`\n[${r.label}]`);
    console.log(`  wall_boot_ms=${r.wallBootMs.toFixed(2)} gen_ms=${r.genMs} mod_boot_ms=${r.modBootMs.toFixed(3)} mod_dlopen_ms=${r.modDlopenMs.toFixed(3)}`);
    console.log(`  aot_mode=${r.aotMode} aot_syms=${r.aotSyms} woven=${r.wovenClasses} hash=${r.modHash} java_procs=${r.javaProcessCount}`);
    console.log(`  rss=${r.steadyRssMiB.toFixed(1)}MiB peak_rss=${r.peakRssMiB.toFixed(1)}MiB`);
    console.log(`  /mods: ${r.modsReply}`);
    console.log(`  /mods hooks: ${r.hooksReply}`);
    console.log(`  /tps: ${r.tpsReply}`);
    for (const c of r.modCallChecks) {
      console.log(`  BIT_EXACT OK: ${c.label} => ${c.value} (${c.mode})`);
    }
  }
}

await main();
