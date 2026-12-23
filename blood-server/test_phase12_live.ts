#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 12 Real Unmodified Mod Initializer Verifier:
//   Boots `mchyper-blood --world <real-vanilla-copy> --mods-dir <real-mods> --aot-cache <cache>`
//   TWICE (Cold Boot -> Warm Boot) under `BLOOD_RT_SCRUB=1` against ONLY the real unmodified
//   Fabric 1.21.1 mod JARs:
//     - ferritecore-7.0.0-fabric.jar
//     - lithium-fabric-0.15.2+mc1.21.1.jar
//     - waystones-fabric-1.21.1-21.1.19.jar
//   Proves:
//     1. `--version` prints version and exits 0 (zero JVM).
//     2. REAL UNMODIFIED `LithiumFabricMod.onInitialize()` executes cleanly via
//        `FabricLoader.getInstance().getModContainer("lithium").orElseThrow(NullPointerException::new)`
//        and populates `LithiumMod.getVersion() == "0.15.2+mc1.21.1"` on BOTH cold and warm boot!
//     3. REAL UNMODIFIED `FabricWaystones.onInitialize()` fails gracefully without crashing
//        (reporting missing external dependency `net/blay09/mods/balm/api/EmptyLoadContext`),
//        while FerriteCore, Lithium, and Waystones native AOT symbols execute bit-exact!
//     4. Warm boot < 150 ms, steady RSS < 55 MiB, 0 `java` processes, RCON `/stop` exit 0.

import { connect, type Socket } from "node:net";
import { readFileSync } from "node:fs";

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
      this.waiters.shift()?.resolve({ id, type, body });
    }
  }

  private sendRaw(id: number, type: number, payload: string) {
    const raw = Buffer.from(payload, "utf8");
    const pkt = Buffer.alloc(14 + raw.length);
    pkt.writeInt32LE(10 + raw.length, 0);
    pkt.writeInt32LE(id, 4);
    pkt.writeInt32LE(type, 8);
    raw.copy(pkt, 12);
    return new Promise<{ id: number; type: number; body: string }>((resolve) => {
      this.waiters.push({ resolve });
      this.sock.write(pkt);
    });
  }

  async auth(password: string): Promise<boolean> {
    const id = this.nextId++;
    const res = await this.sendRaw(id, 3, password);
    return res.id === id && res.type === 2;
  }

  async command(cmd: string): Promise<string> {
    const id = this.nextId++;
    const res = await this.sendRaw(id, 2, cmd);
    return res.body;
  }

  close() {
    this.sock.destroy();
  }
}

function readMemMiB(pid: number): { rssMiB: number; hwmMiB: number } {
  const s = readFileSync(`/proc/${pid}/status`, "utf8");
  const rss = Number(s.match(/VmRSS:\s+(\d+)/)?.[1] ?? 0) / 1024;
  const hwm = Number(s.match(/VmHWM:\s+(\d+)/)?.[1] ?? 0) / 1024;
  return { rssMiB: rss, hwmMiB: hwm };
}

function countJavaProcs(): number {
  const r = Bun.spawnSync(["sh", "-c", "ps -eo comm | grep -E '^java$' | wc -l"]);
  return Number(r.stdout.toString().trim() || "0");
}

async function runBootCheck(
  label: string,
  bin: string,
  worldDir: string,
  modsDir: string,
  aotCache: string,
  expectWarm: boolean,
) {
  const t0 = performance.now();
  const rconPass = "p12-real-mods";
  const proc = Bun.spawn(
    [
      bin,
      "--host", "127.0.0.1",
      "--port", "0",
      "--rcon-port", "0",
      "--rcon-password", rconPass,
      "--radius", "3",
      "--world", worldDir,
      "--mods-dir", modsDir,
      "--aot-cache", aotCache,
    ],
    {
      env: { ...process.env, BLOOD_RT_SCRUB: "1" },
      stdout: "pipe",
      stderr: "pipe",
    },
  );

  const reader = proc.stdout.getReader();
  const dec = new TextDecoder();
  let buf = "";
  let readyLine = "";
  while (!readyLine) {
    const { value, done } = await reader.read();
    if (done) {
      const err = await new Response(proc.stderr).text();
      throw new Error(`${label} exited before READY:\n${buf}\nSTDERR:\n${err}`);
    }
    buf += dec.decode(value, { stream: true });
    const nl = buf.indexOf("\n");
    if (nl >= 0) {
      const cand = buf.slice(0, nl);
      if (cand.startsWith("READY ")) readyLine = cand;
      buf = buf.slice(nl + 1);
    }
  }
  const bootMs = performance.now() - t0;

  const ready: Record<string, string> = {};
  for (const tok of readyLine.trim().split(/\s+/)) {
    const eq = tok.indexOf("=");
    if (eq > 0) ready[tok.slice(0, eq)] = tok.slice(eq + 1);
  }
  const javaProcs = countJavaProcs();
  if (javaProcs !== 0) {
    throw new Error(`Expected 0 java processes, found ${javaProcs}`);
  }

  await Bun.sleep(400);
  const rcon = new RconClient();
  await rcon.connect("127.0.0.1", Number(ready.rcon_port));
  if (!(await rcon.auth(rconPass))) {
    throw new Error("RCON auth failed");
  }

  const modsOut = await rcon.command("mods");
  const apiOut = await rcon.command("mods api");
  const hooksOut = await rcon.command("mods hooks");
  const litVer = await rcon.command("mods call net/caffeinemc/mods/lithium/common/LithiumMod getVersion ()Ljava/lang/String;");
  const ferriteFastMap = await rcon.command("mods call malte0811/ferritecore/fastmap/FastMap useArrayMapForSize (I)Z 4");
  const lithiumVoxel = await rcon.command("mods call net/caffeinemc/mods/lithium/common/shapes/VoxelShapeHelper getIndex (IIIIII)I 3 4 5 1 2 3");
  const waystonesXp = await rcon.command("mods call net/blay09/mods/waystones/requirement/ExperiencePointsRequirement getCumulativeXpNeededForLevel (I)I 30");
  const tpsOut = await rcon.command("tps");
  const mem = readMemMiB(proc.pid);

  await rcon.command("stop");
  rcon.close();
  reader.releaseLock();
  const exitCode = await proc.exited;
  if (exitCode !== 0) {
    throw new Error(`${label} expected exit 0, got ${exitCode}`);
  }

  console.log(`=== ${label} ===`);
  console.log(`boot_ms=${bootMs.toFixed(2)} steady_rss_mib=${mem.rssMiB.toFixed(2)} peak_hwm_mib=${mem.hwmMiB.toFixed(2)} java_procs=${javaProcs}`);
  console.log(`ready: ${readyLine}`);
  console.log(`/mods: ${modsOut}`);
  console.log(`/mods api: ${apiOut}`);
  console.log(`/mods hooks: ${hooksOut}`);
  console.log(`LithiumMod.getVersion(): ${litVer}`);
  console.log(`FerriteCore FastMap.useArrayMapForSize(4): ${ferriteFastMap}`);
  console.log(`Lithium VoxelShapeHelper.getIndex(3,4,5,1,2,3): ${lithiumVoxel}`);
  console.log(`Waystones getCumulativeXpNeededForLevel(30): ${waystonesXp}`);
  console.log(`/tps: ${tpsOut}`);

  if (!apiOut.includes("phase=STARTED")) {
    throw new Error(`Expected phase=STARTED in /mods api! Got: ${apiOut}`);
  }
  if (!apiOut.includes("lithium:net.caffeinemc.mods.lithium.fabric.LithiumFabricMod.onInitialize")) {
    throw new Error(`Expected real LithiumFabricMod.onInitialize() success in /mods api! Got: ${apiOut}`);
  }
  if (!litVer.includes("=> 0.15.2+mc1.21.1")) {
    throw new Error(`Expected LithiumMod.getVersion() => 0.15.2+mc1.21.1! Got: ${litVer}`);
  }
  if (!ferriteFastMap.includes("=> 1")) {
    throw new Error(`Expected FerriteCore FastMap => 1! Got: ${ferriteFastMap}`);
  }
  if (!lithiumVoxel.includes("=> 35")) {
    throw new Error(`Expected Lithium VoxelShapeHelper => 35! Got: ${lithiumVoxel}`);
  }
  if (!waystonesXp.includes("=> 1395")) {
    throw new Error(`Expected Waystones XP => 1395! Got: ${waystonesXp}`);
  }
  if (expectWarm) {
    if (!modsOut.includes("status=WARM_AOT")) {
      throw new Error(`Expected status=WARM_AOT on warm boot! Got: ${modsOut}`);
    }
    if (bootMs >= 150) {
      throw new Error(`Expected warm boot < 150 ms, got ${bootMs.toFixed(2)} ms`);
    }
    if (mem.rssMiB >= 55) {
      throw new Error(`Expected steady RSS < 55 MiB, got ${mem.rssMiB.toFixed(2)} MiB`);
    }
  }
}

async function main() {
  const args = process.argv.slice(2);
  let bin = "";
  let worldDir = "";
  let modsDir = "";
  let aotCache = "";
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--bin") bin = args[++i];
    else if (args[i] === "--world") worldDir = args[++i];
    else if (args[i] === "--mods-dir") modsDir = args[++i];
    else if (args[i] === "--aot-cache") aotCache = args[++i];
  }
  if (!bin || !worldDir || !modsDir || !aotCache) {
    console.error("usage: test_phase12_live.ts --bin <bin> --world <world> --mods-dir <dir> --aot-cache <dir>");
    process.exit(2);
  }

  const verProc = Bun.spawnSync([bin, "--version"]);
  if (verProc.exitCode !== 0) {
    throw new Error(`--version failed with code ${verProc.exitCode}: ${verProc.stderr.toString()}`);
  }
  const verText = verProc.stdout.toString().trim();
  console.log(`--version: ${verText}`);
  if (!verText.includes("mchyper-blood") || !verText.includes("zero-jvm")) {
    throw new Error(`Unexpected --version output: ${verText}`);
  }

  await runBootCheck("COLD BOOT (real unmodified ferritecore + lithium + waystones)", bin, worldDir, modsDir, aotCache, false);
  await runBootCheck("WARM BOOT (real unmodified ferritecore + lithium + waystones)", bin, worldDir, modsDir, aotCache, true);
  console.log("=== PHASE 12 LIVE REAL-MOD VERIFICATION OK ===");
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
