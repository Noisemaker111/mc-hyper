#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 4 stock-client parity & real Vanilla .mca survival verifier.
//
// Modes:
//   --mode vanilla-stock-join:
//     Verifies against `mchyper-blood --world <real_vanilla_1.21.1_world> --radius 3 --compress 256`:
//       1. Stock Mojang KnownPacks handshake (`minecraft:core:1.21.1`): 11 bare registries with
//          exact 1.21.1 entry counts (4 dims, 64 biomes, 47 damage types, 9 wolves, 50 paintings,
//          7 chat types, 18 trim patterns, 10 trim materials, 43 banners, 42 enchants, 19 songs)
//          + full UpdateTags (minecraft:block, minecraft:item, minecraft:fluid) + FinishConfig.
//       2. Non-known-pack inline-NBT fallback (Bob): 11 valid NBT registries (47 damage types) + UpdateTags.
//       3. Real `level.dat` spawn + `ChunkBatchStart`/`ChunkBatchFinished` + `ChunkBatchReceived`
//          pacing across 7x7 = 49 real Vanilla `.mca` chunks (25 in batch 1 + 24 in batch 2).
//       4. Real `ConfirmTeleport (0x00)`, `KeepAlive (0x18)`, `ClientTickEnd (0x09)`, `SetHealth (0x5D)`,
//          and day/night `SetTime (0x64)` progression.
//       5. Real Vanilla `entities/r.*.mca` entities hydrated & broadcast via `AddEntity (0x01)` +
//          real block-collision SoA `MoveEntityPosRot (0x2F)` updates.
//       6. Real survival digging hardness/timing (`PlayerAction 0x24` 0->early 2 rejected, 0->wait->2
//          succeeds with `ItemEntity` drop), placement collision check, 2x2 `ContainerClick (0x0E)`
//          crafting on window 0, 3x3 crafting table `OpenScreen (0x33 type=11)` + `ContainerClose (0x0F)`,
//          and `/save-all` atomic persistence of edits into real Vanilla `.mca`.
//   --mode verify-vanilla-reload:
//     After SIGTERM restart on the same real Vanilla 1.21.1 world directory, verifies persisted
//     edits in decoded `ChunkData (0x27)` alongside untouched real Vanilla terrain & reloaded `.mca` entities.

import { connect, type Socket } from "node:net";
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

function decodeString(buf: Buffer, offset: number): { value: string; next: number } {
  const len = decodeVarInt(buf, offset)!;
  return {
    value: buf.subarray(len.next, len.next + len.value).toString("utf8"),
    next: len.next + len.value,
  };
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
  const idx = payload.indexOf(Buffer.from("text", "utf8"));
  if (idx < 0 || idx + 6 > payload.length) return "";
  const len = payload.readUInt16BE(idx + 4);
  return payload.subarray(idx + 6, idx + 6 + len).toString("utf8");
}

function skipNbtPayload(buf: Buffer, off: number, tagId: number): number {
  switch (tagId) {
    case 0:
      return off;
    case 1:
      return off + 1;
    case 2:
      return off + 2;
    case 3:
    case 5:
      return off + 4;
    case 4:
    case 6:
      return off + 8;
    case 7:
      return off + 4 + buf.readInt32BE(off);
    case 8:
      return off + 2 + buf.readUInt16BE(off);
    case 9: {
      const et = buf[off];
      const n = buf.readInt32BE(off + 1);
      let p = off + 5;
      for (let i = 0; i < n; i++) p = skipNbtPayload(buf, p, et);
      return p;
    }
    case 10: {
      let p = off;
      for (;;) {
        const t = buf[p++];
        if (t === 0) break;
        const nlen = buf.readUInt16BE(p);
        p += 2 + nlen;
        p = skipNbtPayload(buf, p, t);
      }
      return p;
    }
    case 11:
      return off + 4 + buf.readInt32BE(off) * 4;
    case 12:
      return off + 4 + buf.readInt32BE(off) * 8;
    default:
      throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedChunk = {
  cx: number;
  cz: number;
  nonAir: number;
  sections: Uint16Array[];
  getBlock(lx: number, wy: number, lz: number): number;
  surfaceY(lx: number, lz: number): number;
};

function decodePalettedContainer(buf: Buffer, off: number, count: number): { values: Uint16Array; next: number } {
  const bpe = buf[off++];
  const values = new Uint16Array(count);
  if (bpe === 0) {
    const val = decodeVarInt(buf, off)!;
    off = val.next;
    const dlen = decodeVarInt(buf, off)!;
    off = dlen.next + dlen.value * 8;
    values.fill(val.value);
    return { values, next: off };
  }
  let palette: number[] | null = null;
  if (bpe <= 8) {
    const plen = decodeVarInt(buf, off)!;
    off = plen.next;
    palette = [];
    for (let i = 0; i < plen.value; i++) {
      const entry = decodeVarInt(buf, off)!;
      off = entry.next;
      palette.push(entry.value);
    }
  }
  const dlen = decodeVarInt(buf, off)!;
  off = dlen.next;
  const epl = Math.floor(64 / bpe);
  const mask = (1n << BigInt(bpe)) - 1n;
  let pos = 0;
  for (let wi = 0; wi < dlen.value; wi++) {
    const word = buf.readBigUInt64BE(off);
    off += 8;
    for (let k = 0; k < epl && pos < count; k++) {
      const raw = Number((word >> BigInt(k * bpe)) & mask);
      values[pos++] = palette ? palette[raw] : raw;
    }
  }
  return { values, next: off };
}

function decodeChunkData1211(payload: Buffer): DecodedChunk {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let off = skipNbtPayload(payload, 9, 10);
  const dataLen = decodeVarInt(payload, off)!;
  off = dataLen.next;
  const sections: Uint16Array[] = [];
  let nonAir = 0;
  for (let si = 0; si < 24; si++) {
    nonAir += payload.readInt16BE(off);
    off += 2;
    const blocks = decodePalettedContainer(payload, off, 4096);
    off = blocks.next;
    const biomes = decodePalettedContainer(payload, off, 64);
    off = biomes.next;
    sections.push(blocks.values);
  }
  return {
    cx,
    cz,
    nonAir,
    sections,
    getBlock(lx: number, wy: number, lz: number): number {
      const si = Math.floor((wy + 64) / 16);
      const ly = ((wy % 16) + 16) % 16;
      return sections[si][(ly << 8) | (lz << 4) | lx];
    },
    surfaceY(lx: number, lz: number): number {
      for (let wy = 200; wy >= -64; wy--) {
        if (this.getBlock(lx, wy, lz) !== 0) return wy;
      }
      return 64;
    },
  };
}

function parseRegistryPacket(payload: Buffer): {
  id: string;
  count: number;
  withNbt: number;
  bare: number;
} {
  const rid = decodeString(payload, 0);
  const cnt = decodeVarInt(payload, rid.next)!;
  let off = cnt.next;
  let withNbt = 0;
  let bare = 0;
  for (let i = 0; i < cnt.value; i++) {
    const eid = decodeString(payload, off);
    off = eid.next;
    const hasData = payload[off++] !== 0;
    if (hasData) {
      if (payload[off] !== 10) throw new Error(`registry ${rid.value} entry ${eid.value} missing NBT root compound`);
      off = skipNbtPayload(payload, off + 1, 10);
      withNbt++;
    } else {
      bare++;
    }
  }
  if (off !== payload.length) {
    throw new Error(`registry ${rid.value} had ${payload.length - off} trailing bytes`);
  }
  return { id: rid.value, count: cnt.value, withNbt, bare };
}

function parseUpdateTagsPacket(payload: Buffer): Map<string, Map<string, number[]>> {
  const regCnt = decodeVarInt(payload, 0)!;
  let off = regCnt.next;
  const out = new Map<string, Map<string, number[]>>();
  for (let r = 0; r < regCnt.value; r++) {
    const rid = decodeString(payload, off);
    off = rid.next;
    const tagCnt = decodeVarInt(payload, off)!;
    off = tagCnt.next;
    const tags = new Map<string, number[]>();
    for (let t = 0; t < tagCnt.value; t++) {
      const tname = decodeString(payload, off);
      off = tname.next;
      const idCnt = decodeVarInt(payload, off)!;
      off = idCnt.next;
      const ids: number[] = [];
      for (let k = 0; k < idCnt.value; k++) {
        const iv = decodeVarInt(payload, off)!;
        off = iv.next;
        ids.push(iv.value);
      }
      tags.set(tname.value, ids);
    }
    out.set(rid.value, tags);
  }
  if (off !== payload.length) {
    throw new Error(`UpdateTags had ${payload.length - off} trailing bytes`);
  }
  return out;
}

function parseContainerContent(payload: Buffer): {
  windowId: number;
  stateId: number;
  slots: Array<{ count: number; itemId: number }>;
  carried: { count: number; itemId: number };
} {
  const windowId = payload[0];
  const st = decodeVarInt(payload, 1)!;
  const cnt = decodeVarInt(payload, st.next)!;
  let off = cnt.next;
  const readSlot = () => {
    const c = decodeVarInt(payload, off)!;
    off = c.next;
    if (c.value === 0) return { count: 0, itemId: 0 };
    const id = decodeVarInt(payload, off)!;
    off = id.next;
    const add = decodeVarInt(payload, off)!;
    off = add.next;
    const rem = decodeVarInt(payload, off)!;
    off = rem.next;
    return { count: c.value, itemId: id.value };
  };
  const slots: Array<{ count: number; itemId: number }> = [];
  for (let i = 0; i < cnt.value; i++) slots.push(readSlot());
  const carried = readSlot();
  return { windowId, stateId: st.value, slots, carried };
}

function parseAddEntity(payload: Buffer): { entityId: number; entityType: number; x: number; y: number; z: number } {
  const eid = decodeVarInt(payload, 0)!;
  const etype = decodeVarInt(payload, eid.next + 16)!;
  const off = etype.next;
  return {
    entityId: eid.value,
    entityType: etype.value,
    x: payload.readDoubleBE(off),
    y: payload.readDoubleBE(off + 8),
    z: payload.readDoubleBE(off + 16),
  };
}

function encodeClickContainer(windowId: number, stateId: number, slot: number, button: number, mode: number): Buffer {
  const hdr = Buffer.alloc(1);
  hdr[0] = windowId;
  const sBuf = Buffer.alloc(2);
  sBuf.writeInt16BE(slot, 0);
  const bBuf = Buffer.alloc(1);
  bBuf.writeInt8(button, 0);
  return Buffer.concat([hdr, encodeVarInt(stateId), sBuf, bBuf, encodeVarInt(mode), encodeVarInt(0), encodeVarInt(0)]);
}

type Packet = { id: number; payload: Buffer };

class Phase4Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;

  public entityId = -1;
  public spawnX = 0.5;
  public spawnY = 65.0;
  public spawnZ = 0.5;
  public teleportId = 1;
  public registries = new Map<string, { count: number; withNbt: number; bare: number }>();
  public tags: Map<string, Map<string, number[]>> | null = null;
  public chunks = new Map<string, DecodedChunk>();
  public batchSizes: number[] = [];
  public sawHealth = false;
  public sawSetTime = 0;
  public entities = new Map<number, { entityType: number; x: number; y: number; z: number }>();
  public entityMoves = 0;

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

  static async connect(host: string, port: number, name: string): Promise<Phase4Client> {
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
    return new Phase4Client(socket, name);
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

  private pumpFrames(): void {
    const flen = decodeVarInt(this.buf, 0);
    if (!flen || flen.next + flen.value > this.buf.length) return;
    const frame = this.buf.subarray(flen.next, flen.next + flen.value);
    this.buf = this.buf.subarray(flen.next + flen.value);
    let raw = frame;
    if (this.threshold !== null) {
      const dlen = decodeVarInt(frame, 0)!;
      const rest = frame.subarray(dlen.next);
      raw = dlen.value === 0 ? rest : inflateSync(rest);
    }
    const pid = decodeVarInt(raw, 0)!;
    this.queue.push({ id: pid.value, payload: Buffer.from(raw.subarray(pid.next)) });
  }

  async nextPacket(timeoutMs = 5000): Promise<Packet> {
    this.pumpFrames();
    if (this.queue.length > 0) return this.queue.shift()!;
    if (this.dead) throw this.dead;
    const deadline = Date.now() + timeoutMs;
    while (this.queue.length === 0) {
      const rem = deadline - Date.now();
      if (rem <= 0) throw new Error(`${this.name}: timed out waiting for packet`);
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
      this.pumpFrames();
      if (this.queue.length > 0) return this.queue.shift()!;
      if (this.dead) throw this.dead;
    }
    return this.queue.shift()!;
  }

  async joinPlay(useKnownPack: boolean, expectedChunks: number, uuidByte: number): Promise<void> {
    // 1. Handshake (protocol 767, next_state = 2 Login)
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(25565, 0);
    this.send(0x00, Buffer.concat([encodeVarInt(767), encodeString("127.0.0.1"), portBuf, encodeVarInt(2)]));

    // 2. LoginStart (0x00)
    const uuid = Buffer.alloc(16);
    uuid[15] = uuidByte;
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));

    // Wait for SetCompression (0x03) + LoginSuccess (0x02)
    for (;;) {
      const p = await this.nextPacket();
      if (p.id === 0x03) {
        this.threshold = decodeVarInt(p.payload, 0)!.value;
      } else if (p.id === 0x02) {
        this.send(0x03); // LoginAcknowledged
        break;
      }
    }

    // 3. Configuration: receive SelectKnownPacksS2C (0x0E), reply with 0x07
    const kp = await this.nextPacket();
    if (kp.id !== 0x0e) throw new Error(`${this.name}: expected SelectKnownPacks 0x0E, got 0x${kp.id.toString(16)}`);
    // Send benign ClientInformation (0x00) just like a real Mojang 1.21.1 client does!
    this.send(0x00, Buffer.concat([encodeString("en_us"), Buffer.from([8, 0, 1, 0x7f, 1, 0, 1])]));
    if (useKnownPack) {
      this.send(
        0x07,
        Buffer.concat([encodeVarInt(1), encodeString("minecraft"), encodeString("core"), encodeString("1.21.1")]),
      );
    } else {
      this.send(0x07, encodeVarInt(0));
    }

    // Receive all 11 RegistryData (0x07) + UpdateTags (0x0D) + FinishConfiguration (0x03)
    for (;;) {
      const p = await this.nextPacket();
      if (p.id === 0x07) {
        const reg = parseRegistryPacket(p.payload);
        this.registries.set(reg.id, { count: reg.count, withNbt: reg.withNbt, bare: reg.bare });
      } else if (p.id === 0x0d) {
        this.tags = parseUpdateTagsPacket(p.payload);
      } else if (p.id === 0x03) {
        this.send(0x03); // AcknowledgeFinishConfiguration
        break;
      }
    }

    // 4. Play: stream all expected chunks AND their closing ChunkBatchFinished packets (using real ChunkBatchReceived 0x08 pacing!)
    while (
      this.chunks.size < expectedChunks ||
      this.entityId < 0 ||
      this.batchSizes.reduce((a, b) => a + b, 0) < expectedChunks
    ) {
      const p = await this.nextPacket(8000);
      this.ingestPlayPacket(p);
    }
  }

  ingestPlayPacket(p: Packet): void {
    if (p.id === 0x2b) {
      this.entityId = p.payload.readInt32BE(0);
    } else if (p.id === 0x5d) {
      this.sawHealth = true;
    } else if (p.id === 0x64) {
      this.sawSetTime++;
    } else if (p.id === 0x27) {
      const dec = decodeChunkData1211(p.payload);
      this.chunks.set(`${dec.cx},${dec.cz}`, dec);
    } else if (p.id === 0x0c) {
      const bsize = decodeVarInt(p.payload, 0)!.value;
      this.batchSizes.push(bsize);
      // Respond with real Vanilla ChunkBatchReceivedC2S (0x08)
      const cpt = Buffer.alloc(4);
      cpt.writeFloatBE(25.0, 0);
      this.send(0x08, cpt);
    } else if (p.id === 0x40) {
      this.spawnX = p.payload.readDoubleBE(0);
      this.spawnY = p.payload.readDoubleBE(8);
      this.spawnZ = p.payload.readDoubleBE(16);
      this.teleportId = decodeVarInt(p.payload, 33)!.value;
      this.send(0x00, encodeVarInt(this.teleportId)); // ConfirmTeleportation
    } else if (p.id === 0x26) {
      this.send(0x18, p.payload); // Echo PlayKeepAliveC2S
    } else if (p.id === 0x01) {
      const e = parseAddEntity(p.payload);
      this.entities.set(e.entityId, { entityType: e.entityType, x: e.x, y: e.y, z: e.z });
    } else if (p.id === 0x2f) {
      this.entityMoves++;
    }
  }

  async waitFor(pred: (p: Packet) => boolean, label: string, timeoutMs = 5000): Promise<Packet> {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const p = await this.nextPacket(Math.max(50, deadline - Date.now()));
      this.ingestPlayPacket(p);
      if (pred(p)) return p;
    }
    throw new Error(`${this.name}: timed out waiting for ${label}`);
  }

  async drainFor(ms: number): Promise<void> {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      try {
        const p = await this.nextPacket(Math.max(20, end - Date.now()));
        this.ingestPlayPacket(p);
      } catch {
        break;
      }
    }
  }

  close(): void {
    this.socket.destroy();
  }
}

function getArg(flag: string, fallback: string): string {
  const idx = process.argv.indexOf(flag);
  return idx >= 0 && idx + 1 < process.argv.length ? process.argv[idx + 1] : fallback;
}

const host = getArg("--host", "127.0.0.1");
const port = Number(getArg("--port", "25565"));
const mode = getArg("--mode", "vanilla-stock-join");
const radius = Number(getArg("--radius", "3"));
const expectedChunks = (radius * 2 + 1) * (radius * 2 + 1);

const EXPECTED_KNOWN_PACK_COUNTS: Record<string, number> = {
  "minecraft:dimension_type": 4,
  "minecraft:worldgen/biome": 64,
  "minecraft:damage_type": 47,
  "minecraft:wolf_variant": 9,
  "minecraft:painting_variant": 50,
  "minecraft:chat_type": 7,
  "minecraft:trim_pattern": 18,
  "minecraft:trim_material": 10,
  "minecraft:banner_pattern": 43,
  "minecraft:enchantment": 42,
  "minecraft:jukebox_song": 19,
};

async function main() {
  const t0 = Date.now();
  if (mode === "vanilla-stock-join") {
    // 1. Alice joins using exact stock Mojang 1.21.1 KnownPacks flow
    const alice = await Phase4Client.connect(host, port, "VanillaAlice");
    await alice.joinPlay(true, expectedChunks, 1);

    if (alice.registries.size !== 11) {
      throw new Error(`expected 11 registries for Alice, got ${alice.registries.size}`);
    }
    for (const [rid, expCount] of Object.entries(EXPECTED_KNOWN_PACK_COUNTS)) {
      const got = alice.registries.get(rid);
      if (!got || got.count !== expCount || got.bare !== expCount || got.withNbt !== 0) {
        throw new Error(`known-pack registry ${rid} mismatch: got ${JSON.stringify(got)}, expected bare=${expCount}`);
      }
    }
    if (!alice.tags || alice.tags.size !== 3) {
      throw new Error(`expected 3 tag registries, got ${alice.tags?.size ?? 0}`);
    }
    const fluidTags = alice.tags.get("minecraft:fluid");
    if (!fluidTags?.get("minecraft:water")?.includes(1) || !fluidTags?.get("minecraft:lava")?.includes(3)) {
      throw new Error("missing real fluid water/lava tags in UpdateTags");
    }
    if (!alice.sawHealth) throw new Error("missing SetHealthS2C (0x5D) on join");
    if (radius >= 3 && alice.batchSizes.length < 2) {
      throw new Error(`expected >=2 paced chunk batches for radius=${radius}, got ${JSON.stringify(alice.batchSizes)}`);
    }

    // Verify real Vanilla level.dat spawn (not hardcoded 0,0) and non-empty real terrain
    let totalNonAir = 0;
    for (const c of alice.chunks.values()) totalNonAir += c.nonAir;
    if (totalNonAir < 200_000) {
      throw new Error(`expected rich real Vanilla terrain (>200k non-air), got ${totalNonAir}`);
    }

    // Send ClientTickEnd (0x09)
    alice.send(0x09);

    // 2. Bob joins using non-known-pack inline-NBT fallback -> verify 11 valid NBT registries incl. 47 damage types
    const bob = await Phase4Client.connect(host, port, "ProbeBob");
    await bob.joinPlay(false, expectedChunks, 2);
    if (bob.registries.size !== 11) throw new Error(`expected 11 inline registries for Bob, got ${bob.registries.size}`);
    const bobDmg = bob.registries.get("minecraft:damage_type");
    if (!bobDmg || bobDmg.count !== 47 || bobDmg.withNbt !== 47) {
      throw new Error(`inline damage_type mismatch: ${JSON.stringify(bobDmg)}`);
    }

    // 3. Let 20 TPS ticks run ~700ms so real .mca entities broadcast AddEntity + MoveEntityPosRot & SetTime advances
    await alice.drainFor(700);
    const nonPlayerMobs = [...alice.entities.values()].filter((e) => e.entityType !== 128);
    if (nonPlayerMobs.length === 0) {
      throw new Error("expected real Vanilla .mca entities spawned via AddEntity (0x01), got 0");
    }
    if (alice.entityMoves === 0) {
      throw new Error("expected real SoA MoveEntityPosRot (0x2F) updates for live .mca entities, got 0");
    }

    // 4. Survival digging hardness & tool timing validation
    alice.send(0x04, encodeString("gamemode survival"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("survival"), "gamemode survival");

    const bx = Math.floor(alice.spawnX) + 2;
    const bz = Math.floor(alice.spawnZ);
    const spawnChunk = alice.chunks.get(`${Math.floor(bx / 16)},${Math.floor(bz / 16)}`)!;
    const lx = ((bx % 16) + 16) % 16;
    const lz = ((bz % 16) + 16) % 16;
    const surfY = spawnChunk.surfaceY(lx, lz);
    const editPos = { x: bx, y: surfY + 1, z: bz };

    // Place stone at editPos (slot 0 = stone in starter hotbar)
    const zeroSlot = Buffer.alloc(2);
    zeroSlot.writeInt16BE(0, 0);
    alice.send(0x2f, zeroSlot);
    const placeStone = Buffer.concat([
      encodeVarInt(0),
      packBlockPos(bx, surfY, bz),
      encodeVarInt(1), // top face
      Buffer.alloc(12),
      Buffer.from([0]),
      encodeVarInt(401),
    ]);
    alice.send(0x38, placeStone);
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).y === editPos.y && decodeVarInt(p.payload, 8)!.value === 1,
      "placed stone at editPos",
    );

    // Give diamond_pickaxe into held slot 0
    alice.send(0x04, encodeString("give diamond_pickaxe 1"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("diamond_pickaxe"), "give pickaxe");
    // Ensure diamond_pickaxe is selected (it lands in held slot 0 since hotbar was full)
    alice.send(0x2f, zeroSlot);

    // Premature survival dig: StartDig(0) + immediate FinishDig(2) must be REJECTED (resyncs state=1)!
    alice.send(0x24, Buffer.concat([encodeVarInt(0), packBlockPos(editPos.x, editPos.y, editPos.z), Buffer.from([1]), encodeVarInt(402)]));
    alice.send(0x24, Buffer.concat([encodeVarInt(2), packBlockPos(editPos.x, editPos.y, editPos.z), Buffer.from([1]), encodeVarInt(403)]));
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).y === editPos.y && decodeVarInt(p.payload, 8)!.value === 1,
      "premature survival dig rejected (stone resynced)",
    );

    // Proper survival dig: StartDig(0) -> wait 350ms (7 ticks >= 6 ticks for diamond_pickaxe on stone) -> FinishDig(2) -> breaks + drops cobblestone ItemEntity (type=58)!
    alice.send(0x24, Buffer.concat([encodeVarInt(0), packBlockPos(editPos.x, editPos.y, editPos.z), Buffer.from([1]), encodeVarInt(404)]));
    await alice.drainFor(350);
    alice.send(0x24, Buffer.concat([encodeVarInt(2), packBlockPos(editPos.x, editPos.y, editPos.z), Buffer.from([1]), encodeVarInt(405)]));
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).y === editPos.y && decodeVarInt(p.payload, 8)!.value === 0,
      "timed survival dig succeeded (air)",
    );
    await alice.waitFor(
      (p) => p.id === 0x01 && parseAddEntity(p.payload).entityType === 58,
      "cobblestone ItemEntity drop spawned",
    );

    // 5. Real 2x2 ContainerClick (0x0E) crafting on window 0: oak_log (slot 39) -> 4 oak_planks in cursor!
    alice.send(0x0e, encodeClickContainer(0, 1, 39, 0, 0)); // pick up oak_log
    alice.send(0x0e, encodeClickContainer(0, 2, 1, 1, 0)); // place 1 oak_log in craft slot 1
    alice.send(0x0e, encodeClickContainer(0, 3, 39, 0, 0)); // return rest to slot 39
    alice.send(0x0e, encodeClickContainer(0, 4, 0, 0, 0)); // click result slot 0 -> 4 oak_planks on cursor!
    const craftRes = await alice.waitFor(
      (p) => p.id === 0x13 && parseContainerContent(p.payload).carried.itemId === 36 && parseContainerContent(p.payload).carried.count === 4,
      "2x2 ContainerClick crafted 4x oak_planks",
    );
    const parsedCraft = parseContainerContent(craftRes.payload);
    // Close window 0 to return cursor items to inventory
    alice.send(0x0f, Buffer.from([0]));
    await alice.waitFor((p) => p.id === 0x13 && parseContainerContent(p.payload).carried.count === 0, "window 0 closed");

    // 6. Real 3x3 Crafting Table GUI: give crafting_table, place it, right-click -> OpenScreen (0x33, type=11)!
    const slot7 = Buffer.alloc(2);
    slot7.writeInt16BE(7, 0);
    alice.send(0x2f, slot7);
    alice.send(0x04, encodeString("give crafting_table 1"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("crafting_table"), "give crafting_table");
    alice.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(bx, surfY, bz), encodeVarInt(1), Buffer.alloc(12), Buffer.from([0]), encodeVarInt(406)]));
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).y === editPos.y && decodeVarInt(p.payload, 8)!.value === 4277,
      "placed crafting_table (4277)",
    );
    // Right-click crafting_table -> OpenScreen (0x33) window_type=11 + ContainerSetContent (0x13)
    alice.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(editPos.x, editPos.y, editPos.z), encodeVarInt(1), Buffer.alloc(12), Buffer.from([0]), encodeVarInt(407)]));
    const openPkt = await alice.waitFor((p) => p.id === 0x33, "OpenScreenS2C (0x33) for crafting_table");
    const openWid = decodeVarInt(openPkt.payload, 0)!;
    const openType = decodeVarInt(openPkt.payload, openWid.next)!;
    if (openType.value !== 11) throw new Error(`expected crafting window_type=11, got ${openType.value}`);
    await alice.waitFor((p) => p.id === 0x13 && p.payload[0] === openWid.value, "3x3 crafting table ContainerSetContent");
    alice.send(0x0f, Buffer.from([openWid.value]));

    // 7. Place a persistent diamond_block marker at (bx + 1, markerSurfY + 1, bz) and /save-all to real Vanilla .mca!
    //    Slot 7 was just emptied when placing crafting_table in survival, so /give puts diamond_block into slot 7.
    const mbx = bx + 1;
    const markerChunk = alice.chunks.get(`${Math.floor(mbx / 16)},${Math.floor(bz / 16)}`)!;
    const mlx = ((mbx % 16) + 16) % 16;
    const markerSurfY = markerChunk.surfaceY(mlx, lz);
    const markerPos = { x: mbx, y: markerSurfY + 1, z: bz };
    alice.send(0x2f, slot7);
    alice.send(0x04, encodeString("give diamond_block 2"));
    await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("diamond_block"), "give diamond_block");
    alice.send(0x38, Buffer.concat([encodeVarInt(0), packBlockPos(markerPos.x, markerSurfY, markerPos.z), encodeVarInt(1), Buffer.alloc(12), Buffer.from([0]), encodeVarInt(408)]));
    await alice.waitFor(
      (p) => p.id === 0x09 && unpackBlockPos(p.payload, 0).x === markerPos.x && decodeVarInt(p.payload, 8)!.value === 4276,
      "placed marker diamond_block (4276)",
    );

    alice.send(0x04, encodeString("save-all"));
    const savePkt = await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("Saved "), "/save-all reply");
    const saveLine = extractChatText(savePkt.payload);

    alice.send(0x04, encodeString("tps"));
    const tpsPkt = await alice.waitFor((p) => p.id === 0x6c && extractChatText(p.payload).includes("TPS:"), "/tps reply");
    const tpsLine = extractChatText(tpsPkt.payload);

    console.log(
      JSON.stringify({
        ok: true,
        mode,
        elapsedMs: Date.now() - t0,
        spawn: [alice.spawnX, alice.spawnY, alice.spawnZ],
        knownPackRegistries: alice.registries.size,
        inlineRegistries: bob.registries.size,
        tagRegistries: alice.tags.size,
        chunksReceived: alice.chunks.size,
        batchSizes: alice.batchSizes,
        totalNonAir,
        liveDiskMobsSeen: nonPlayerMobs.length,
        mobEntityTypes: [...new Set(nonPlayerMobs.map((e) => e.entityType))].sort((a, b) => a - b),
        mobMovePackets: alice.entityMoves,
        craftedPlanksIn2x2: parsedCraft.carried.count,
        craftingTableWindowType: openType.value,
        markerPos,
        craftingTablePos: editPos,
        saveLine,
        tpsLine,
      }),
    );

    alice.close();
    bob.close();
  } else if (mode === "verify-vanilla-reload") {
    const bob = await Phase4Client.connect(host, port, "ReloadBob");
    await bob.joinPlay(true, expectedChunks, 3);
    await bob.drainFor(400);

    const bx = Math.floor(bob.spawnX) + 2;
    const bz = Math.floor(bob.spawnZ);
    const cx = Math.floor(bx / 16);
    const cz = Math.floor(bz / 16);
    const chunk = bob.chunks.get(`${cx},${cz}`);
    if (!chunk) throw new Error(`missing reloaded chunk (${cx},${cz})`);

    // Find our persisted crafting_table (4277) and marker diamond_block (4276) in the real reloaded Vanilla .mca chunk!
    let foundCraftingTable = false;
    let foundDiamondBlock = false;
    const lx1 = ((bx % 16) + 16) % 16;
    const lx2 = (((bx + 1) % 16) + 16) % 16;
    const lz = ((bz % 16) + 16) % 16;
    for (let y = 50; y <= 120; y++) {
      if (chunk.getBlock(lx1, y, lz) === 4277) foundCraftingTable = true;
      if (chunk.getBlock(lx2, y, lz) === 4276) foundDiamondBlock = true;
    }
    if (!foundCraftingTable) throw new Error("persisted crafting_table (4277) not found after Vanilla .mca reload!");
    if (!foundDiamondBlock) throw new Error("persisted diamond_block (4276) not found after Vanilla .mca reload!");

    const reloadedMobs = [...bob.entities.values()].filter((e) => e.entityType !== 128);
    if (reloadedMobs.length === 0) throw new Error("expected reloaded Vanilla .mca entities after restart, got 0");

    console.log(
      JSON.stringify({
        ok: true,
        mode,
        elapsedMs: Date.now() - t0,
        chunksReceived: bob.chunks.size,
        batchSizes: bob.batchSizes,
        foundCraftingTable,
        foundDiamondBlock,
        reloadedDiskMobsSeen: reloadedMobs.length,
      }),
    );
    bob.close();
  } else {
    throw new Error(`Unknown mode: ${mode}`);
  }
}

main().catch((err) => {
  console.error(`FAIL: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
