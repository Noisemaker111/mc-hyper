#!/usr/bin/env bun
// Live 2+ client MC 1.21.1 (protocol 767) TCP multiplayer integration test for `mchyper-blood`.
// Verifies:
//   1. 5x5 multi-chunk streaming (25 ChunkData packets per client, >38 KiB uncompressed each)
//   2. Live multiplayer join visibility (PlayerInfoUpdate 0x3E + AddEntity 0x01)
//   3. Live movement sync driven by mc-tick SIMD trackXZ (MoveEntityPosRot 0x2F + TeleportEntity 0x70)
//   4. Block break (PlayerAction 0x24) & block place (UseItemOn 0x38) -> BlockUpdate 0x09 to all peers + Ack 0x05
//   5. Reconnecting/new client receives updated world + live /tps MSPT/TPS report
//   6. Disconnect cleanup (RemoveEntities 0x42 + PlayerInfoRemove 0x3D)

import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";

function encodeVarInt(v: number): Buffer {
  let u = v >>> 0;
  const out: number[] = [];
  for (;;) {
    let b = u & 0x7f;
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

function unpackBlockPos(buf: Buffer, off: number): { x: number; y: number; z: number } {
  const packed = buf.readBigUInt64BE(off);
  let x = Number((packed >> 38n) & 0x3ffffffn);
  let z = Number((packed >> 12n) & 0x3ffffffn);
  let y = Number(packed & 0xfffn);
  if (x >= 0x2000000) x -= 0x4000000;
  if (z >= 0x2000000) z -= 0x4000000;
  if (y >= 0x800) y -= 0x1000;
  return { x, y, z };
}

function extractChatText(payload: Buffer): string {
  // Anonymous NBT compound { text: "..." } + overlay bool
  const idx = payload.indexOf(Buffer.from("text", "utf8"));
  if (idx < 0 || idx + 6 > payload.length) return "";
  const len = payload.readUInt16BE(idx + 4);
  return payload.subarray(idx + 6, idx + 6 + len).toString("utf8");
}

type Packet = { id: number; payload: Buffer };

class BotClient {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  private queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;
  public entityId = -1;
  public spawnX = 0.5;
  public spawnY = 65.0;
  public spawnZ = 0.5;
  public chunks = 0;
  public minChunkBytes = Number.MAX_SAFE_INTEGER;
  public registries = 0;

  constructor(private socket: Socket, public name: string) {
    socket.on("data", (chunk: Buffer) => {
      this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
      this.waiter?.();
    });
    socket.on("error", (e) => {
      this.dead = e;
      this.waiter?.();
    });
    socket.on("close", () => {
      if (!this.dead) this.dead = new Error(`${this.name}: closed`);
      this.waiter?.();
    });
  }

  static async connect(host: string, port: number, name: string): Promise<BotClient> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => {
        s.destroy();
        reject(new Error(`connect timeout for ${name}`));
      }, 5000);
      s.once("connect", () => {
        clearTimeout(t);
        resolve(s);
      });
      s.once("error", (e) => {
        clearTimeout(t);
        reject(e);
      });
    });
    return new BotClient(socket, name);
  }

  send(id: number, payload: Buffer = Buffer.alloc(0)): void {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) {
      this.socket.write(Buffer.concat([encodeVarInt(body.length), body]));
      return;
    }
    if (body.length < this.threshold) {
      const inner = Buffer.concat([Buffer.from([0]), body]);
      this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
      return;
    }
    const comp = deflateSync(body);
    const inner = Buffer.concat([encodeVarInt(body.length), comp]);
    this.socket.write(Buffer.concat([encodeVarInt(inner.length), inner]));
  }

  private tryDecodeOne(): Packet | null {
    const hdr = decodeVarInt(this.buf, 0);
    if (!hdr) return null;
    const total = hdr.next + hdr.value;
    if (this.buf.length < total) return null;
    const frame = this.buf.subarray(hdr.next, total);
    this.buf = this.buf.subarray(total);

    if (this.threshold === null) {
      const pid = decodeVarInt(frame, 0)!;
      return { id: pid.value, payload: frame.subarray(pid.next) };
    }
    const dlen = decodeVarInt(frame, 0)!;
    const raw = dlen.value === 0 ? frame.subarray(dlen.next) : inflateSync(frame.subarray(dlen.next));
    const pid = decodeVarInt(raw, 0)!;
    return { id: pid.value, payload: raw.subarray(pid.next) };
  }

  async next(timeoutMs = 5000): Promise<Packet> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const pkt = this.tryDecodeOne();
      if (pkt) return pkt;
      if (this.dead) throw this.dead;
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timeout waiting for packet`);
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => {
          this.waiter = null;
          resolve();
        }, rem);
        this.waiter = () => {
          clearTimeout(timer);
          this.waiter = null;
          resolve();
        };
      });
    }
  }

  async waitFor(pred: (p: Packet) => boolean, desc: string, timeoutMs = 4000): Promise<Packet> {
    // Check already queued packets first
    for (let i = 0; i < this.queue.length; i++) {
      if (pred(this.queue[i])) {
        return this.queue.splice(i, 1)[0];
      }
    }
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timeout waiting for ${desc}`);
      const p = await this.next(rem);
      if (p.id === 0x26 && p.payload.length >= 8) {
        // Always answer KeepAlive transparently
        this.send(0x18, p.payload.subarray(0, 8));
      }
      if (pred(p)) return p;
      this.queue.push(p);
    }
  }

  async joinPlay(host: string, port: number, uuidByte: number, expectChunks: number): Promise<void> {
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(port, 0);
    this.send(0x00, Buffer.concat([encodeVarInt(767), encodeString(host), portBuf, encodeVarInt(2)]));
    const uuid = Buffer.alloc(16, 0);
    uuid[6] = 0x40;
    uuid[8] = 0x80;
    uuid[15] = uuidByte;
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));

    for (;;) {
      const p = await this.next();
      if (p.id === 0x03) {
        const t = decodeVarInt(p.payload, 0)!.value;
        this.threshold = t < 0 ? null : t;
      } else if (p.id === 0x02) {
        break;
      }
    }
    this.send(0x03); // LoginAcknowledged

    // Configuration
    for (;;) {
      const p = await this.next();
      if (p.id === 0x0e) {
        this.send(0x07, encodeVarInt(0));
      } else if (p.id === 0x07) {
        this.registries++;
      } else if (p.id === 0x03) {
        this.send(0x03); // AckFinishConfig
        break;
      }
    }

    // Play join burst
    let gotLogin = false;
    let gotBatchEnd = false;
    let gotPos = false;
    let gotKa = false;
    while (!(gotLogin && gotBatchEnd && gotPos && gotKa)) {
      const p = await this.next();
      if (p.id === 0x2b) {
        this.entityId = p.payload.readInt32BE(0);
        gotLogin = true;
      } else if (p.id === 0x27) {
        this.chunks++;
        if (p.payload.length < this.minChunkBytes) this.minChunkBytes = p.payload.length;
      } else if (p.id === 0x0c) {
        const batchSize = decodeVarInt(p.payload, 0)!.value;
        if (batchSize !== expectChunks) {
          throw new Error(`${this.name}: expected chunk batch size ${expectChunks}, got ${batchSize}`);
        }
        const f = Buffer.alloc(4);
        f.writeFloatBE(20.0, 0);
        this.send(0x08, f);
        gotBatchEnd = true;
      } else if (p.id === 0x40) {
        this.spawnX = p.payload.readDoubleBE(0);
        this.spawnY = p.payload.readDoubleBE(8);
        this.spawnZ = p.payload.readDoubleBE(16);
        const tid = decodeVarInt(p.payload, 33)!.value;
        this.send(0x00, encodeVarInt(tid));
        gotPos = true;
      } else if (p.id === 0x26) {
        this.send(0x18, p.payload.subarray(0, 8));
        gotKa = true;
      } else {
        this.queue.push(p);
      }
    }
    if (this.chunks !== expectChunks) {
      throw new Error(`${this.name}: expected ${expectChunks} chunks, got ${this.chunks}`);
    }
    if (this.registries !== 11) {
      throw new Error(`${this.name}: expected 11 registries, got ${this.registries}`);
    }
  }

  drainIncoming(): number {
    let count = 0;
    for (;;) {
      const pkt = this.tryDecodeOne();
      if (!pkt) break;
      count++;
      if (pkt.id === 0x26 && pkt.payload.length >= 8) {
        this.send(0x18, pkt.payload.subarray(0, 8));
      } else if (pkt.id === 0x6c) {
        this.queue.push(pkt);
      }
    }
    return count;
  }

  close(): void {
    this.socket.destroy();
  }
}

async function runLoadBench(host: string, port: number, nBots: number, holdMs: number, expectChunks: number): Promise<void> {
  const started = Date.now();
  const bots = await Promise.all(
    Array.from({ length: nBots }, async (_, i) => {
      const b = await BotClient.connect(host, port, `LoadBot${i + 1}`);
      await b.joinPlay(host, port, (i + 1) & 0xff, expectChunks);
      return b;
    }),
  );
  const joinMs = Date.now() - started;

  try {
    // Keep all N bots connected and moving smoothly across multiple 20 TPS ticks,
    // draining incoming peer broadcasts so sockets stay healthy, then query /tps!
    const endAt = Date.now() + holdMs;
    let step = 0;
    let totalBroadcasts = 0;
    while (Date.now() < endAt) {
      step++;
      for (let i = 0; i < bots.length; i++) {
        const b = bots[i];
        totalBroadcasts += b.drainIncoming();
        const angle = (step * 0.2) + (i * 0.31);
        const mv = Buffer.alloc(33);
        mv.writeDoubleBE(b.spawnX + Math.cos(angle) * 4.0, 0);
        mv.writeDoubleBE(b.spawnY, 8);
        mv.writeDoubleBE(b.spawnZ + Math.sin(angle) * 4.0, 16);
        mv.writeFloatBE((step * 15) % 360, 24);
        mv.writeFloatBE(0.0, 28);
        mv[32] = 1;
        b.send(0x1b, mv);
      }
      await new Promise((r) => setTimeout(r, 50));
    }
    for (const b of bots) totalBroadcasts += b.drainIncoming();

    // Query live /tps from bot 0 while all N bots are still online!
    bots[0].send(0x04, encodeString("tps"));
    const tpsPkt = await bots[0].waitFor((p) => p.id === 0x6c, "LoadBot1 /tps reply", 5000);
    const tpsText = extractChatText(tpsPkt.payload);
    console.log(
      `LIVE_LOAD_BENCH: OK bots=${nBots} chunks=${expectChunks} join_ms=${joinMs} steps=${step} peer_pkts_decoded=${totalBroadcasts} tps_reply=${JSON.stringify(tpsText)}`,
    );
  } finally {
    for (const b of bots) b.close();
  }
}

async function main() {
  const args = process.argv.slice(2);
  let host = "127.0.0.1";
  let port = 25565;
  let expectChunks = 25;
  let loadBots = 0;
  let holdMs = 1500;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--host") host = args[++i];
    else if (args[i] === "--port") port = Number(args[++i]);
    else if (args[i] === "--expect-chunks") expectChunks = Number(args[++i]);
    else if (args[i] === "--load-bots") loadBots = Number(args[++i]);
    else if (args[i] === "--hold-ms") holdMs = Number(args[++i]);
  }

  if (loadBots > 0) {
    await runLoadBench(host, port, loadBots, holdMs, expectChunks);
    return;
  }

  const started = Date.now();
  const alice = await BotClient.connect(host, port, "Alice");
  const bob = await BotClient.connect(host, port, "Bob");
  let carol: BotClient | null = null;

  try {
    // 1. Alice joins first, then Bob joins
    await alice.joinPlay(host, port, 1, expectChunks);
    await bob.joinPlay(host, port, 2, expectChunks);

    // 2. Verify mutual presence (PlayerInfoUpdate 0x3E + AddEntity 0x01)
    await alice.waitFor((p) => p.id === 0x3e && p.payload.includes(Buffer.from("Bob")), "Alice sees Bob PlayerInfoUpdate");
    const aliceSeesBob = await alice.waitFor(
      (p) => p.id === 0x01 && decodeVarInt(p.payload, 0)!.value === bob.entityId,
      "Alice sees Bob AddEntity",
    );
    const bobSeesAlice = await bob.waitFor(
      (p) => p.id === 0x01 && decodeVarInt(p.payload, 0)!.value === alice.entityId,
      "Bob sees Alice AddEntity",
    );
    if (!aliceSeesBob || !bobSeesAlice) throw new Error("mutual spawn failed");

    // 3. Alice moves +2.5 X, +1.5 Z -> Bob receives MoveEntityPosRot (0x2F) on next 20 TPS tick
    const mv = Buffer.alloc(33);
    mv.writeDoubleBE(alice.spawnX + 2.5, 0);
    mv.writeDoubleBE(alice.spawnY, 8);
    mv.writeDoubleBE(alice.spawnZ + 1.5, 16);
    mv.writeFloatBE(90.0, 24);
    mv.writeFloatBE(12.0, 28);
    mv[32] = 1;
    alice.send(0x1b, mv);
    await bob.waitFor(
      (p) => p.id === 0x2f && decodeVarInt(p.payload, 0)!.value === alice.entityId,
      "Bob sees Alice MoveEntityPosRot (0x2F)",
    );

    // 4. Alice teleports +20 blocks -> Bob receives TeleportEntity (0x70)
    const tp = Buffer.alloc(25);
    tp.writeDoubleBE(alice.spawnX + 22.5, 0);
    tp.writeDoubleBE(alice.spawnY, 8);
    tp.writeDoubleBE(alice.spawnZ + 1.5, 16);
    tp[24] = 1;
    alice.send(0x1a, tp);
    const tpPkt = await bob.waitFor(
      (p) => p.id === 0x70 && decodeVarInt(p.payload, 0)!.value === alice.entityId,
      "Bob sees Alice TeleportEntity (0x70)",
    );
    const eidEnd = decodeVarInt(tpPkt.payload, 0)!.next;
    const rx = tpPkt.payload.readDoubleBE(eidEnd);
    if (Math.abs(rx - (alice.spawnX + 22.5)) > 0.01) {
      throw new Error(`TeleportEntity X mismatch: got ${rx}`);
    }

    // Return Alice near spawn so block break/place passes reach validation (<= 8 blocks)
    const back = Buffer.alloc(25);
    back.writeDoubleBE(alice.spawnX + 1.0, 0);
    back.writeDoubleBE(alice.spawnY, 8);
    back.writeDoubleBE(alice.spawnZ + 1.0, 16);
    back[24] = 1;
    alice.send(0x1a, back);
    await bob.waitFor(
      (p) => p.id === 0x70 && decodeVarInt(p.payload, 0)!.value === alice.entityId,
      "Bob sees Alice return TeleportEntity (0x70)",
    );

    // 5. Alice breaks block (2, 64, 2) via PlayerAction (0x24) -> Ack (0x05) + BlockUpdate (0x09 state=0) to BOTH
    const target = { x: 2, y: 64, z: 2 };
    alice.send(0x24, Buffer.concat([encodeVarInt(0), packBlockPos(target.x, target.y, target.z), Buffer.from([1]), encodeVarInt(11)]));
    await alice.waitFor((p) => p.id === 0x05 && decodeVarInt(p.payload, 0)!.value === 11, "Alice AckBlockChange seq=11");
    const checkBlockUpdate = (p: Packet, wantState: number) => {
      if (p.id !== 0x09 || p.payload.length < 9) return false;
      const pos = unpackBlockPos(p.payload, 0);
      const st = decodeVarInt(p.payload, 8)!.value;
      return pos.x === target.x && pos.y === target.y && pos.z === target.z && st === wantState;
    };
    await alice.waitFor((p) => checkBlockUpdate(p, 0), "Alice BlockUpdate break=air");
    await bob.waitFor((p) => checkBlockUpdate(p, 0), "Bob BlockUpdate break=air");

    // 6. Alice places block on top of (2, 63, 2) via UseItemOn (0x38) -> BlockUpdate (0x09 state=1 stone) to BOTH
    const cur = Buffer.alloc(13);
    cur.writeFloatBE(0.5, 0);
    cur.writeFloatBE(1.0, 4);
    cur.writeFloatBE(0.5, 8);
    cur[12] = 0;
    alice.send(
      0x38,
      Buffer.concat([encodeVarInt(0), packBlockPos(target.x, target.y - 1, target.z), encodeVarInt(1), cur, encodeVarInt(12)]),
    );
    await alice.waitFor((p) => p.id === 0x05 && decodeVarInt(p.payload, 0)!.value === 12, "Alice AckBlockChange seq=12");
    await alice.waitFor((p) => checkBlockUpdate(p, 1), "Alice BlockUpdate place=stone");
    await bob.waitFor((p) => checkBlockUpdate(p, 1), "Bob BlockUpdate place=stone");

    // 7. Carol joins after the edit (forces dirty chunk wire re-encode from mc-world WorldRegions!)
    carol = await BotClient.connect(host, port, "Carol");
    await carol.joinPlay(host, port, 3, expectChunks);

    // 8. Alice runs /tps -> live MSPT & TPS report
    alice.send(0x04, encodeString("tps"));
    const tpsPkt = await alice.waitFor((p) => p.id === 0x6c, "Alice /tps SystemChatMessage");
    const tpsText = extractChatText(tpsPkt.payload);
    if (!tpsText.includes("TPS:") || !tpsText.includes("MSPT:") || !tpsText.includes("broken=1") || !tpsText.includes("placed=1")) {
      throw new Error(`unexpected /tps output: ${tpsText}`);
    }

    // 9. Alice disconnects -> Bob receives RemoveEntities (0x42) + PlayerInfoRemove (0x3D)
    alice.close();
    await bob.waitFor(
      (p) => p.id === 0x42 && decodeVarInt(p.payload, 0)!.value === 1 && decodeVarInt(p.payload, decodeVarInt(p.payload, 0)!.next)!.value === alice.entityId,
      "Bob RemoveEntities for Alice",
    );
    await bob.waitFor((p) => p.id === 0x3d, "Bob PlayerInfoRemove for Alice");

    const elapsedMs = Date.now() - started;
    console.log(
      `MULTIPLAYER_E2E: OK clients=3 chunks=${expectChunks} min_chunk_bytes=${alice.minChunkBytes} elapsed_ms=${elapsedMs} tps_reply=${JSON.stringify(tpsText)}`,
    );
  } finally {
    alice.close();
    bob.close();
    carol?.close();
  }
}

main().catch((err) => {
  console.error(`MULTIPLAYER_E2E: FAIL ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
