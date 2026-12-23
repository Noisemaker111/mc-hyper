#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 13 E2E Verifier:
//   Boots `mchyper-blood` (Linux or Windows `.exe`), connects a real Protocol-767 TCP client
//   + real RCON client, and proves end-to-end:
//     1. `--version` prints `mchyper-blood 1.21.1-p13` and exits 0.
//     2. Brigadier `CommandsS2C (0x11)` includes `enderman`, `trial_chamber`, `woodland_mansion`,
//        `igloo`, and `swamp_hut`.
//     3. `/summon minecraft:enderman` spawns a live Enderman streamed over TCP via `AddEntity (0x01)`
//        with exact Protocol-767 `entity_type == 33`.
//     4. Attacking the live Enderman with a diamond sword via `Interact (0x16)` provokes & teleports
//        it >=8 blocks away, streaming `TeleportEntity (0x70)` over TCP.
//     5. `/locate structure` locates all 4 Phase 6 structures (`trial_chamber`, `woodland_mansion`,
//        `igloo`, `swamp_hut`), and teleporting to the located Trial Chamber & opening its reward
//        chest streams `OpenScreen (0x33)` + `ContainerSetContent (0x13)` with real Vanilla loot!

import { connect, type Socket } from "node:net";
import { inflateSync, deflateSync } from "node:zlib";

function writeVarInt(v: number): Buffer {
  const out: number[] = [];
  let u = v >>> 0;
  do {
    let b = u & 0x7f;
    u >>>= 7;
    if (u !== 0) b |= 0x80;
    out.push(b);
  } while (u !== 0);
  return Buffer.from(out);
}

function readVarInt(buf: Buffer, off: number): [number, number] {
  let num = 0;
  let shift = 0;
  let p = off;
  while (true) {
    if (p >= buf.length) throw new Error("truncated varint");
    const b = buf[p++];
    num |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) return [num | 0, p];
    shift += 7;
    if (shift > 35) throw new Error("varint too big");
  }
}

function writeString(s: string): Buffer {
  const b = Buffer.from(s, "utf8");
  return Buffer.concat([writeVarInt(b.length), b]);
}

function readString(buf: Buffer, off: number): [string, number] {
  const [len, p] = readVarInt(buf, off);
  return [buf.subarray(p, p + len).toString("utf8"), p + len];
}

function packBlockPos(x: number, y: number, z: number): bigint {
  const bx = BigInt.asUintN(26, BigInt(x));
  const bz = BigInt.asUintN(26, BigInt(z));
  const by = BigInt.asUintN(12, BigInt(y));
  return (bx << 38n) | (bz << 12n) | by;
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

  async auth(pw: string) {
    return this.sendRaw(this.nextId++, 3, pw);
  }
  async exec(cmd: string) {
    return this.sendRaw(this.nextId++, 2, cmd);
  }
  close() {
    this.sock.destroy();
  }
}

class McClient767 {
  private sock!: Socket;
  private rx = Buffer.alloc(0);
  private thresh = -1;
  phase: "login" | "config" | "play" = "login";
  commandsRaw: Buffer | null = null;
  commandsNodeCount = 0;
  chatLog: string[] = [];
  addedEntities: Array<{ eid: number; type: number; x: number; y: number; z: number }> = [];
  teleportedEntities: Array<{ eid: number; x: number; y: number; z: number }> = [];
  openWindowId = -1;
  containerItems: Array<{ slot: number; itemId: number; count: number }> = [];
  pos = { x: 0, y: 66, z: 0 };

  async connect(host: string, port: number, username: string): Promise<void> {
    await new Promise<void>((resolve, reject) => {
      this.sock = connect({ host, port }, () => resolve());
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.rx = Buffer.concat([this.rx, chunk]);
        this.pump();
      });
    });

    // Handshake -> Login
    const hs = Buffer.concat([
      writeVarInt(767),
      writeString(host),
      Buffer.from([(port >> 8) & 0xff, port & 0xff]),
      writeVarInt(2),
    ]);
    this.send(0x00, hs);
    const uuid = Buffer.alloc(16);
    uuid[15] = 0x13;
    this.send(0x00, Buffer.concat([writeString(username), uuid]));

    await this.waitUntil(() => this.phase === "play" && this.commandsRaw !== null, 8000, "play+commands");
  }

  send(id: number, body: Buffer) {
    const inner = Buffer.concat([writeVarInt(id), body]);
    let frame: Buffer;
    if (this.thresh >= 0) {
      if (inner.length >= this.thresh) {
        const comp = deflateSync(inner);
        frame = Buffer.concat([writeVarInt(inner.length), comp]);
      } else {
        frame = Buffer.concat([writeVarInt(0), inner]);
      }
    } else {
      frame = inner;
    }
    this.sock.write(Buffer.concat([writeVarInt(frame.length), frame]));
  }

  private pump() {
    while (this.rx.length > 0) {
      let frameLen: number;
      let off: number;
      try {
        [frameLen, off] = readVarInt(this.rx, 0);
      } catch {
        break;
      }
      if (this.rx.length < off + frameLen) break;
      const frame = this.rx.subarray(off, off + frameLen);
      this.rx = this.rx.subarray(off + frameLen);

      let payload = frame;
      if (this.thresh >= 0) {
        const [dataLen, dOff] = readVarInt(frame, 0);
        const raw = frame.subarray(dOff);
        payload = dataLen === 0 ? raw : inflateSync(raw);
      }
      const [pid, pOff] = readVarInt(payload, 0);
      const body = payload.subarray(pOff);
      this.handlePacket(pid, body);
    }
  }

  private handlePacket(pid: number, body: Buffer) {
    if (this.phase === "login") {
      if (pid === 0x03) {
        const [t] = readVarInt(body, 0);
        this.thresh = t;
      } else if (pid === 0x02) {
        this.send(0x03, Buffer.alloc(0)); // Login Acknowledged
        this.phase = "config";
      }
    } else if (this.phase === "config") {
      if (pid === 0x0e) {
        // SelectKnownPacks -> echo 1 known pack minecraft:core:1.21.1
        this.send(0x07, Buffer.concat([writeVarInt(1), writeString("minecraft"), writeString("core"), writeString("1.21.1")]));
      } else if (pid === 0x03) {
        this.send(0x03, Buffer.alloc(0)); // FinishConfigurationAck
        this.phase = "play";
      }
    } else {
      if (pid === 0x26) {
        // KeepAlive S2C -> echo C2S 0x18
        this.send(0x18, body.subarray(0, 8));
      } else if (pid === 0x0c) {
        // ChunkBatchFinished -> ack C2S 0x08
        const f = Buffer.alloc(4);
        f.writeFloatBE(25.0, 0);
        this.send(0x08, f);
      } else if (pid === 0x40) {
        // SyncPlayerPos -> ConfirmTeleport C2S 0x00
        this.pos.x = body.readDoubleBE(0);
        this.pos.y = body.readDoubleBE(8);
        this.pos.z = body.readDoubleBE(16);
        const [tid] = readVarInt(body, 33);
        this.send(0x00, writeVarInt(tid));
      } else if (pid === 0x11) {
        this.commandsRaw = Buffer.from(body);
        const [n] = readVarInt(body, 0);
        this.commandsNodeCount = n;
      } else if (pid === 0x6c) {
        // SystemChat (anonymous NBT string: tag=8, u16 len, utf8)
        if (body.length >= 3 && body[0] === 8) {
          const slen = body.readUInt16BE(1);
          this.chatLog.push(body.subarray(3, 3 + slen).toString("utf8"));
        } else {
          this.chatLog.push(body.toString("utf8"));
        }
      } else if (pid === 0x01) {
        // AddEntity: eid(varint), uuid(16), type(varint), x,y,z (f64)
        const [eid, o1] = readVarInt(body, 0);
        const o2 = o1 + 16;
        const [etype, o3] = readVarInt(body, o2);
        const x = body.readDoubleBE(o3);
        const y = body.readDoubleBE(o3 + 8);
        const z = body.readDoubleBE(o3 + 16);
        this.addedEntities.push({ eid, type: etype, x, y, z });
      } else if (pid === 0x70) {
        // TeleportEntity: eid(varint), x,y,z(f64)
        const [eid, o1] = readVarInt(body, 0);
        const x = body.readDoubleBE(o1);
        const y = body.readDoubleBE(o1 + 8);
        const z = body.readDoubleBE(o1 + 16);
        this.teleportedEntities.push({ eid, x, y, z });
      } else if (pid === 0x33) {
        // OpenScreen
        const [wid] = readVarInt(body, 0);
        this.openWindowId = wid;
      } else if (pid === 0x13) {
        // ContainerSetContent
        const wid = body[0];
        if (wid === this.openWindowId) {
          let p = 1;
          [, p] = readVarInt(body, p); // stateId
          const [cnt, p2] = readVarInt(body, p);
          p = p2;
          const items: Array<{ slot: number; itemId: number; count: number }> = [];
          for (let s = 0; s < cnt && p < body.length; s++) {
            const [itemCount, q1] = readVarInt(body, p);
            p = q1;
            if (itemCount > 0) {
              const [itemId, q2] = readVarInt(body, p);
              const [addN, q3] = readVarInt(body, q2);
              const [remN, q4] = readVarInt(body, q3);
              p = q4;
              // Skip simple component payload if present (for chest loot count verification we only need slot < 27)
              if (s < 27) items.push({ slot: s, itemId, count: itemCount });
              if (addN > 0 || remN > 0) break;
            }
          }
          this.containerItems = items;
        }
      }
    }
  }

  sendCommand(cmd: string) {
    const clean = cmd.startsWith("/") ? cmd.slice(1) : cmd;
    this.send(0x04, writeString(clean));
  }

  attackEntity(eid: number) {
    // Interact C2S (0x16): entityId(varint), type=1(attack), sneaking=false
    this.send(0x16, Buffer.concat([writeVarInt(eid), writeVarInt(1), Buffer.from([0])]));
  }

  useItemOnBlock(x: number, y: number, z: number) {
    // UseItemOn C2S (0x38): hand=0, pos(i64), face=1(top), cursor(3*f32), inside=0, seq=1
    const posBuf = Buffer.alloc(8);
    posBuf.writeBigInt64BE(packBlockPos(x, y, z), 0);
    const cur = Buffer.alloc(12);
    cur.writeFloatBE(0.5, 0);
    cur.writeFloatBE(0.5, 4);
    cur.writeFloatBE(0.5, 8);
    this.send(0x38, Buffer.concat([writeVarInt(0), posBuf, writeVarInt(1), cur, Buffer.from([0]), writeVarInt(1)]));
  }

  async waitUntil(pred: () => boolean, timeoutMs: number, label: string) {
    const end = Date.now() + timeoutMs;
    while (Date.now() < end) {
      if (pred()) return;
      await Bun.sleep(25);
    }
    throw new Error(`Timed out waiting for ${label}`);
  }

  close() {
    this.sock.destroy();
  }
}

const binIdx = process.argv.indexOf("--bin");
const binPath = binIdx >= 0 ? process.argv[binIdx + 1] : process.env.MCHYPER_BIN;
if (!binPath) throw new Error("Pass --bin <path-to-mchyper-blood>");

// 1. Verify --version
const verProc = Bun.spawnSync([binPath, "--version"], { stdout: "pipe", stderr: "pipe" });
const verOut = new TextDecoder().decode(verProc.stdout).trim();
if (verProc.exitCode !== 0 || !verOut.includes("1.21.1-p13")) {
  throw new Error(`Unexpected --version output (rc=${verProc.exitCode}): ${verOut}`);
}
console.log(`VERSION_OK: ${verOut}`);

// 2. Spawn live server on ephemeral ports with seed 42
const proc = Bun.spawn(
  [binPath, "--host", "127.0.0.1", "--port", "0", "--rcon-port", "0", "--rcon-password", "phase13pass", "--radius", "2", "--seed", "42"],
  { stdout: "pipe", stderr: "pipe" },
);

const reader = proc.stdout.getReader();
let readyLine = "";
let buf = "";
while (true) {
  const { value, done } = await reader.read();
  if (done) break;
  buf += new TextDecoder().decode(value);
  const nl = buf.indexOf("\n");
  if (nl >= 0) {
    readyLine = buf.slice(0, nl).trim();
    break;
  }
}
if (!readyLine.startsWith("READY ")) throw new Error(`Bad READY line: ${readyLine}`);
const port = Number(readyLine.match(/port=(\d+)/)?.[1] ?? 0);
const rconPort = Number(readyLine.match(/rcon_port=(\d+)/)?.[1] ?? 0);
if (!port || !rconPort) throw new Error(`Missing ports in: ${readyLine}`);

const client = new McClient767();
const rcon = new RconClient();

try {
  await client.connect("127.0.0.1", port, "Phase13Tester");
  await rcon.connect("127.0.0.1", rconPort);
  const authRes = await rcon.auth("phase13pass");
  if (authRes.id < 0) throw new Error("RCON auth failed");

  // 3. Verify Brigadier command tree contains enderman + all 4 Phase 6 structures
  const cmdStr = client.commandsRaw!.toString("latin1");
  for (const lit of ["enderman", "trial_chamber", "woodland_mansion", "igloo", "swamp_hut"]) {
    if (!cmdStr.includes(lit)) throw new Error(`Brigadier tree missing literal: ${lit}`);
  }

  // 4. Live /summon minecraft:enderman -> verify AddEntity (entity_type == 33) over TCP!
  const ex = Math.floor(client.pos.x) + 2;
  const ey = Math.floor(client.pos.y);
  const ez = Math.floor(client.pos.z);
  client.sendCommand(`/summon minecraft:enderman ${ex}.5 ${ey} ${ez}.5`);
  await client.waitUntil(() => client.addedEntities.some((e) => e.type === 33), 5000, "AddEntity(enderman=33)");
  const em = client.addedEntities.find((e) => e.type === 33)!;

  // Give diamond sword + hit live Enderman -> verify TeleportEntity (0x70) >= 8 blocks!
  await rcon.exec("give Phase13Tester diamond_sword 1");
  await Bun.sleep(100);
  client.attackEntity(em.eid);
  await client.waitUntil(
    () => client.teleportedEntities.some((t) => t.eid === em.eid && Math.abs(t.x - em.x) >= 8.0),
    5000,
    "TeleportEntity(enderman)",
  );
  const emTp = client.teleportedEntities.find((t) => t.eid === em.eid)!;

  // 5. Verify /locate structure for all 4 Phase 6 structures
  const located: Record<string, [number, number, number]> = {};
  for (const sname of ["trial_chamber", "woodland_mansion", "igloo", "swamp_hut"]) {
    const res = await rcon.exec(`locate structure ${sname}`);
    const m = res.body.match(/\[(-?\d+),\s*(-?\d+),\s*(-?\d+)\]/);
    if (!m) throw new Error(`Failed /locate structure ${sname}: ${res.body}`);
    located[sname] = [Number(m[1]), Number(m[2]), Number(m[3])];
  }

  // 6. Teleport to the located Trial Chamber & open its real reward chest!
  const [tx, ty, tz] = located.trial_chamber;
  const chestX = tx - 21;
  const chestY = ty + 1;
  const chestZ = tz - 2;
  await rcon.exec(`tp Phase13Tester ${chestX + 2}.5 ${chestY} ${chestZ}.5`);
  await Bun.sleep(250);
  client.useItemOnBlock(chestX, chestY, chestZ);
  await client.waitUntil(() => client.openWindowId > 0 && client.containerItems.length >= 1, 5000, "TrialChamber chest loot");

  const tpsRes = await rcon.exec("tps");
  const stopRes = await rcon.exec("stop");
  client.close();
  rcon.close();
  const rc = await proc.exited;
  if (rc !== 0) throw new Error(`Expected clean exit 0, got ${rc}`);

  console.log(
    `PHASE13_LIVE_OK brigadier_nodes=${client.commandsNodeCount} enderman_eid=${em.eid} enderman_type=${em.type} teleport_dx=${(emTp.x - em.x).toFixed(1)} trial_chamber=[${tx},${ty},${tz}] woodland_mansion=[${located.woodland_mansion.join(",")}] igloo=[${located.igloo.join(",")}] swamp_hut=[${located.swamp_hut.join(",")}] trial_chest_loot_stacks=${client.containerItems.length} stop="${stopRes.body}" tps="${tpsRes.body}"`,
  );
} catch (err) {
  client.close();
  rcon.close();
  proc.kill();
  throw err;
}
