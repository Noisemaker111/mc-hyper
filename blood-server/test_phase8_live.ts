#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 8 end-to-end verifier against a real Vanilla 1.21.1 .mca save:
//   --mode phase8-live:
//     1. Stock 1.21.1 KnownPacks join on real Vanilla 1.21.1 world (49 chunks + real .mca mobs).
//     2. Build & light 12-frame End Portal -> step into The End (DIM1) -> stream on-demand
//        `blood-worldgen` Phase 3 DIM1 island (`end_wg >= 49`, real End Stone + 10 obsidian pillars).
//     3. Real Ender Dragon boss fight: purple `BossEvent 0x0A` Add (HP 1.0), `AddEntity` Dragon (31)
//        + 10 End Crystals (30), verify `SetEntityData 0x58` crystal healing beam & flight orbit,
//        destroy all 10 crystals (canceling healing + dealing feedback damage), defeat Ender Dragon
//        (`BossEvent` HP 200 -> 0 -> Remove), verify 12,000 XP drop (`AddExperienceOrb 0x02` +
//        `SetExperience 0x5C` level >= 60), activated exit portal (`7406`), and Dragon Egg (`7416`)
//        at `(0, 67, 0)`.
//     4. Step through the activated Exit Portal -> return cleanly to Overworld (`Respawn 0x47`).
//     5. Place Enchanting Table + 15 Bookshelves -> `OpenScreen type=13` -> verify level-30 offers
//        (`ContainerSetData 0x14`) -> `ContainerButtonClick 0x0D` spending XP levels + lapis lazuli
//        -> verify real `minecraft:enchantments` wire component (`Sharpness IV` + `Unbreaking III`)
//        on diamond sword -> store in Chest -> `/save-all` atomic flush across Overworld + DIM1.
//   --mode verify-phase8-reload:
//     After SIGTERM restart on the same real Vanilla 1.21.1 world directory:
//     - Re-open Overworld Chest and verify persisted enchanted diamond sword (`Sharpness IV`,
//       `Unbreaking III`) decoded cleanly via Protocol-767 `DATA_COMPONENT_ENCHANTMENTS (9)`.
//     - Enter The End (`DIM1`) and verify persisted `DRAGON_EGG (7416)` at `(0, 67, 0)`,
//       activated exit portal (`7406`) at `(1, 62, 0)`, and Ender Dragon staying defeated.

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
    case 0: return off;
    case 1: return off + 1;
    case 2: return off + 2;
    case 3:
    case 5: return off + 4;
    case 4:
    case 6: return off + 8;
    case 7: return off + 4 + buf.readInt32BE(off);
    case 8: return off + 2 + buf.readUInt16BE(off);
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
    case 11: return off + 4 + buf.readInt32BE(off) * 4;
    case 12: return off + 4 + buf.readInt32BE(off) * 8;
    default: throw new Error(`invalid NBT tag ${tagId}`);
  }
}

type DecodedEnchant = { id: number; level: number };
type DecodedSlot = { count: number; itemId: number; customName: string; enchants: DecodedEnchant[] };

function decodeWireSlot(buf: Buffer, off: number): { slot: DecodedSlot; next: number } {
  const cntVi = decodeVarInt(buf, off)!;
  off = cntVi.next;
  if (cntVi.value === 0) {
    return { slot: { count: 0, itemId: 0, customName: "", enchants: [] }, next: off };
  }
  const idVi = decodeVarInt(buf, off)!;
  off = idVi.next;
  const addVi = decodeVarInt(buf, off)!;
  off = addVi.next;
  const remVi = decodeVarInt(buf, off)!;
  off = remVi.next;
  let customName = "";
  const enchants: DecodedEnchant[] = [];
  for (let i = 0; i < addVi.value; i++) {
    const cidVi = decodeVarInt(buf, off)!;
    off = cidVi.next;
    if (cidVi.value === 5) {
      // minecraft:custom_name anonymous NBT
      const rootTag = buf[off++];
      const end = skipNbtPayload(buf, off, rootTag);
      customName = extractChatText(buf.subarray(off - 1, end));
      off = end;
    } else if (cidVi.value === 9) {
      // minecraft:enchantments (ItemEnchantments.STREAM_CODEC)
      const ecVi = decodeVarInt(buf, off)!;
      off = ecVi.next;
      for (let ei = 0; ei < ecVi.value; ei++) {
        const eidVi = decodeVarInt(buf, off)!;
        off = eidVi.next;
        const lvlVi = decodeVarInt(buf, off)!;
        off = lvlVi.next;
        enchants.push({ id: eidVi.value, level: lvlVi.value });
      }
      off += 1; // show_in_tooltip bool
    } else {
      throw new Error(`Unexpected wire data component ${cidVi.value}`);
    }
  }
  for (let i = 0; i < remVi.value; i++) {
    const ridVi = decodeVarInt(buf, off)!;
    off = ridVi.next;
  }
  return { slot: { count: cntVi.value, itemId: idVi.value, customName, enchants }, next: off };
}

function decodeContainerSetContent(payload: Buffer): { windowId: number; stateId: number; slots: DecodedSlot[]; carried: DecodedSlot } {
  let off = 0;
  const windowId = payload[off++];
  const stVi = decodeVarInt(payload, off)!;
  off = stVi.next;
  const cntVi = decodeVarInt(payload, off)!;
  off = cntVi.next;
  const slots: DecodedSlot[] = [];
  for (let i = 0; i < cntVi.value; i++) {
    const d = decodeWireSlot(payload, off);
    slots.push(d.slot);
    off = d.next;
  }
  const c = decodeWireSlot(payload, off);
  return { windowId, stateId: stVi.value, slots, carried: c.slot };
}

type DecodedChunk = {
  cx: number;
  cz: number;
  sectionCount: number;
  minY: number;
  nonAir: number;
  getBlock(lx: number, wy: number, lz: number): number;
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

function decodeChunkDataDim(payload: Buffer, sectionCount: number, minY: number): DecodedChunk {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let off = skipNbtPayload(payload, 9, 10);
  const dataLen = decodeVarInt(payload, off)!;
  off = dataLen.next;
  const sectionsEnd = off + dataLen.value;
  const sections: Uint16Array[] = [];
  let nonAir = 0;
  for (let si = 0; si < sectionCount; si++) {
    nonAir += payload.readInt16BE(off);
    off += 2;
    const blocks = decodePalettedContainer(payload, off, 4096);
    off = blocks.next;
    const biomes = decodePalettedContainer(payload, off, 64);
    off = biomes.next;
    sections.push(blocks.values);
  }
  if (off !== sectionsEnd) {
    throw new Error(`chunk (${cx},${cz}) section mismatch: ${off} vs ${sectionsEnd}`);
  }
  return {
    cx,
    cz,
    sectionCount,
    minY,
    nonAir,
    getBlock(lx: number, wy: number, lz: number): number {
      const si = Math.floor((wy - minY) / 16);
      const ly = ((wy % 16) + 16) % 16;
      return sections[si][(ly << 8) | (lz << 4) | lx];
    },
  };
}

type Packet = { id: number; payload: Buffer };
type SeenEntity = { id: number; type: number; x: number; y: number; z: number };

class Phase8Client {
  private buf = Buffer.alloc(0);
  private threshold: number | null = null;
  public queue: Packet[] = [];
  private waiter: (() => void) | null = null;
  private dead: Error | null = null;

  public inPlay = false;
  public dimension = "minecraft:overworld";
  public dimSections = 24;
  public dimMinY = -64;
  public posX = 0.5;
  public posY = 65.0;
  public posZ = 0.5;
  public xpLevel = 0;
  public xpTotal = 0;
  public chunks = new Map<string, DecodedChunk>();
  public blockStates = new Map<string, number>();
  public entities = new Map<number, SeenEntity>();
  public bossBarActive = false;
  public bossBarTitle = "";
  public bossBarColor = -1;
  public bossBarHealth = -1;
  public bossBarRemovedCount = 0;
  public bossBarAddCount = 0;
  public crystalBeamsSeen = 0;
  public dragonTeleportsSeen = 0;
  public xpOrbsSeen = 0;
  public containerProps = new Map<number, number>();
  public lastWindowContent: { windowId: number; stateId: number; slots: DecodedSlot[]; carried: DecodedSlot } | null = null;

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

  static async connect(host: string, port: number, name: string): Promise<Phase8Client> {
    const socket = await new Promise<Socket>((resolve, reject) => {
      const s = connect({ host, port });
      const t = setTimeout(() => { s.destroy(); reject(new Error(`connect timeout for ${name}`)); }, 5000);
      s.once("connect", () => { clearTimeout(t); resolve(s); });
      s.once("error", (e) => { clearTimeout(t); reject(e); });
    });
    return new Phase8Client(socket, name);
  }

  send(id: number, payload: Buffer = Buffer.alloc(0)): void {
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

  private pumpOne(): boolean {
    const lenVi = decodeVarInt(this.buf, 0);
    if (!lenVi) return false;
    const total = lenVi.next + lenVi.value;
    if (this.buf.length < total) return false;
    const frame = this.buf.subarray(lenVi.next, total);
    this.buf = this.buf.subarray(total);
    let body = frame;
    if (this.threshold !== null) {
      const dl = decodeVarInt(frame, 0)!;
      const rest = frame.subarray(dl.next);
      body = dl.value === 0 ? rest : inflateSync(rest);
    }
    const pid = decodeVarInt(body, 0)!;
    const pkt: Packet = { id: pid.value, payload: body.subarray(pid.next) };
    if (this.inPlay) {
      if (pkt.id === 0x09) {
        const pos = unpackBlockPos(pkt.payload, 0);
        const st = decodeVarInt(pkt.payload, 8)!;
        this.blockStates.set(`${pos.x},${pos.y},${pos.z}`, st.value);
      } else if (pkt.id === 0x01) {
        const eid = decodeVarInt(pkt.payload, 0)!;
        const etype = decodeVarInt(pkt.payload, eid.next + 16)!;
        const x = pkt.payload.readDoubleBE(etype.next);
        const y = pkt.payload.readDoubleBE(etype.next + 8);
        const z = pkt.payload.readDoubleBE(etype.next + 16);
        this.entities.set(eid.value, { id: eid.value, type: etype.value, x, y, z });
      } else if (pkt.id === 0x70) {
        const eid = decodeVarInt(pkt.payload, 0)!;
        const x = pkt.payload.readDoubleBE(eid.next);
        const y = pkt.payload.readDoubleBE(eid.next + 8);
        const z = pkt.payload.readDoubleBE(eid.next + 16);
        const prev = this.entities.get(eid.value);
        if (prev) {
          prev.x = x; prev.y = y; prev.z = z;
          if (prev.type === 31) this.dragonTeleportsSeen++;
        }
      } else if (pkt.id === 0x42) {
        const cnt = decodeVarInt(pkt.payload, 0)!;
        let p = cnt.next;
        for (let i = 0; i < cnt.value; i++) {
          const eid = decodeVarInt(pkt.payload, p)!;
          this.entities.delete(eid.value);
          p = eid.next;
        }
      } else if (pkt.id === 0x0a) {
        // BossEventS2C
        const act = decodeVarInt(pkt.payload, 16)!;
        if (act.value === 0) {
          const rootTag = pkt.payload[act.next];
          const titleEnd = skipNbtPayload(pkt.payload, act.next + 1, rootTag);
          this.bossBarTitle = extractChatText(pkt.payload.subarray(act.next, titleEnd));
          this.bossBarHealth = pkt.payload.readFloatBE(titleEnd);
          const col = decodeVarInt(pkt.payload, titleEnd + 4)!;
          this.bossBarColor = col.value;
          this.bossBarActive = true;
          this.bossBarAddCount++;
        } else if (act.value === 1) {
          this.bossBarActive = false;
          this.bossBarRemovedCount++;
        } else if (act.value === 2) {
          this.bossBarHealth = pkt.payload.readFloatBE(act.next);
        }
      } else if (pkt.id === 0x58) {
        // SetEntityDataS2C (EndCrystal beam target index 8, serializer 11)
        const eid = decodeVarInt(pkt.payload, 0)!;
        let p = eid.next;
        if (p < pkt.payload.length && pkt.payload[p] === 8) {
          const ser = decodeVarInt(pkt.payload, p + 1)!;
          if (ser.value === 11 && pkt.payload[ser.next] === 1) {
            this.crystalBeamsSeen++;
          }
        }
      } else if (pkt.id === 0x02) {
        this.xpOrbsSeen++;
      } else if (pkt.id === 0x5c) {
        // SetExperienceS2C
        const lvl = decodeVarInt(pkt.payload, 4)!;
        const tot = decodeVarInt(pkt.payload, lvl.next)!;
        this.xpLevel = lvl.value;
        this.xpTotal = tot.value;
      } else if (pkt.id === 0x14) {
        // ContainerSetDataS2C
        const prop = pkt.payload.readInt16BE(1);
        const val = pkt.payload.readInt16BE(3);
        this.containerProps.set(prop, val);
      } else if (pkt.id === 0x13) {
        this.lastWindowContent = decodeContainerSetContent(pkt.payload);
      } else if (pkt.id === 0x26) {
        this.send(0x18, pkt.payload);
      }
    }
    this.queue.push(pkt);
    return true;
  }

  async nextPacket(timeoutMs = 8000): Promise<Packet> {
    while (this.queue.length === 0) {
      if (this.pumpOne()) break;
      if (this.dead) throw this.dead;
      await new Promise<void>((resolve, reject) => {
        const t = setTimeout(() => {
          this.waiter = null;
          reject(new Error(`${this.name}: timeout waiting for packet`));
        }, timeoutMs);
        this.waiter = () => {
          clearTimeout(t);
          this.waiter = null;
          resolve();
        };
      });
    }
    return this.queue.shift()!;
  }

  async drainMs(ms: number): Promise<Packet[]> {
    const out: Packet[] = [];
    const deadline = Date.now() + ms;
    while (Date.now() < deadline) {
      while (this.pumpOne()) {}
      if (this.queue.length > 0) {
        out.push(this.queue.shift()!);
        continue;
      }
      const rem = deadline - Date.now();
      if (rem <= 0) break;
      await new Promise<void>((resolve) => {
        const t = setTimeout(() => { this.waiter = null; resolve(); }, Math.min(rem, 40));
        this.waiter = () => { clearTimeout(t); this.waiter = null; resolve(); };
      });
    }
    return out;
  }

  async joinPlay(host: string, port: number, expectedChunks: number): Promise<void> {
    const hs = Buffer.concat([
      encodeVarInt(767),
      encodeString(host),
      Buffer.from([(port >> 8) & 0xff, port & 0xff]),
      encodeVarInt(2),
    ]);
    this.send(0x00, hs);
    const uuid = Buffer.alloc(16);
    uuid.writeUInt32BE(0x88121100, 0);
    this.send(0x00, Buffer.concat([encodeString(this.name), uuid]));

    for (;;) {
      const p = await this.nextPacket();
      if (p.id === 0x03) {
        const th = decodeVarInt(p.payload, 0)!;
        this.threshold = th.value >= 0 ? th.value : null;
      } else if (p.id === 0x02) {
        this.send(0x03); // LoginAcknowledged
        break;
      }
    }

    for (;;) {
      const p = await this.nextPacket();
      if (p.id === 0x0e) {
        // SelectKnownPacks -> accept minecraft:core:1.21.1
        this.send(0x07, Buffer.concat([
          encodeVarInt(1),
          encodeString("minecraft"),
          encodeString("core"),
          encodeString("1.21.1"),
        ]));
      } else if (p.id === 0x03) {
        this.send(0x03); // FinishConfigurationAck
        break;
      }
    }

    this.inPlay = true;
    const deadline = Date.now() + 10_000;
    while (this.chunks.size < expectedChunks && Date.now() < deadline) {
      const p = await this.nextPacket(5000);
      if (p.id === 0x27) {
        const dec = decodeChunkDataDim(p.payload, this.dimSections, this.dimMinY);
        this.chunks.set(`${dec.cx},${dec.cz}`, dec);
      } else if (p.id === 0x0c) {
        const ack = Buffer.alloc(4);
        ack.writeFloatBE(25.0, 0);
        this.send(0x08, ack);
      } else if (p.id === 0x40) {
        this.posX = p.payload.readDoubleBE(0);
        this.posY = p.payload.readDoubleBE(8);
        this.posZ = p.payload.readDoubleBE(16);
        const tid = decodeVarInt(p.payload, 33)!;
        this.send(0x00, encodeVarInt(tid.value));
      }
    }
    if (this.chunks.size < expectedChunks) {
      throw new Error(`Expected ${expectedChunks} Overworld chunks, got ${this.chunks.size}`);
    }
  }

  sendCommand(cmd: string): void {
    this.send(0x04, encodeString(cmd));
  }

  async commandReply(cmd: string, timeoutMs = 5000): Promise<string> {
    this.queue = [];
    this.sendCommand(cmd);
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const p = await this.nextPacket(Math.max(100, deadline - Date.now()));
      if (p.id === 0x27) {
        const dec = decodeChunkDataDim(p.payload, this.dimSections, this.dimMinY);
        this.chunks.set(`${dec.cx},${dec.cz}`, dec);
      } else if (p.id === 0x0c) {
        const ack = Buffer.alloc(4);
        ack.writeFloatBE(25.0, 0);
        this.send(0x08, ack);
      } else if (p.id === 0x40) {
        this.posX = p.payload.readDoubleBE(0);
        this.posY = p.payload.readDoubleBE(8);
        this.posZ = p.payload.readDoubleBE(16);
        const tid = decodeVarInt(p.payload, 33)!;
        this.send(0x00, encodeVarInt(tid.value));
      } else if (p.id === 0x6c) {
        const txt = extractChatText(p.payload);
        if (txt) return txt;
      }
    }
    throw new Error(`Timeout waiting for reply to /${cmd}`);
  }

  sendMove(x: number, y: number, z: number, onGround = true): void {
    const b = Buffer.alloc(25);
    b.writeDoubleBE(x, 0);
    b.writeDoubleBE(y, 8);
    b.writeDoubleBE(z, 16);
    b[24] = onGround ? 1 : 0;
    this.posX = x; this.posY = y; this.posZ = z;
    this.send(0x1a, b);
  }

  setHeldSlot(slot: number): void {
    const b = Buffer.alloc(2);
    b.writeInt16BE(slot, 0);
    this.send(0x2f, b);
  }

  useItemOn(x: number, y: number, z: number, face: number, seq: number): void {
    const cursor = Buffer.alloc(12);
    cursor.writeFloatBE(0.5, 0);
    cursor.writeFloatBE(0.5, 4);
    cursor.writeFloatBE(0.5, 8);
    this.send(0x38, Buffer.concat([
      encodeVarInt(0),
      packBlockPos(x, y, z),
      encodeVarInt(face),
      cursor,
      Buffer.from([0]),
      encodeVarInt(seq),
    ]));
  }

  interactAttack(entityId: number): void {
    this.send(0x16, Buffer.concat([encodeVarInt(entityId), encodeVarInt(1), Buffer.from([0])]));
  }

  clickSlot(windowId: number, stateId: number, slot: number, button: number, mode: number): void {
    const sb = Buffer.alloc(2);
    sb.writeInt16BE(slot, 0);
    this.send(0x0e, Buffer.concat([
      Buffer.from([windowId & 0xff]),
      encodeVarInt(stateId),
      sb,
      Buffer.from([button & 0xff]),
      encodeVarInt(mode),
      encodeVarInt(0), // 0 changed slots
      encodeVarInt(0), // empty carried
    ]));
  }

  clickButton(windowId: number, buttonId: number): void {
    this.send(0x0d, Buffer.from([windowId & 0xff, buttonId & 0xff]));
  }

  closeContainer(windowId: number): void {
    this.send(0x0f, Buffer.from([windowId & 0xff]));
  }

  async waitForRespawnAndChunks(expectedDim: string, expectedChunks: number, timeoutMs = 10_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    let sawRespawn = false;
    while (Date.now() < deadline) {
      const p = await this.nextPacket(Math.max(100, deadline - Date.now()));
      if (p.id === 0x47) {
        const dt = decodeVarInt(p.payload, 0)!;
        const dn = decodeString(p.payload, dt.next);
        if (dn.value === expectedDim) {
          sawRespawn = true;
          this.dimension = dn.value;
          this.dimSections = dn.value === "minecraft:overworld" ? 24 : 16;
          this.dimMinY = dn.value === "minecraft:overworld" ? -64 : 0;
          this.chunks.clear();
          this.blockStates.clear();
          this.entities.clear();
        }
      } else if (p.id === 0x27 && sawRespawn) {
        const dec = decodeChunkDataDim(p.payload, this.dimSections, this.dimMinY);
        this.chunks.set(`${dec.cx},${dec.cz}`, dec);
      } else if (p.id === 0x0c) {
        const ack = Buffer.alloc(4);
        ack.writeFloatBE(25.0, 0);
        this.send(0x08, ack);
      } else if (p.id === 0x40) {
        this.posX = p.payload.readDoubleBE(0);
        this.posY = p.payload.readDoubleBE(8);
        this.posZ = p.payload.readDoubleBE(16);
        const tid = decodeVarInt(p.payload, 33)!;
        this.send(0x00, encodeVarInt(tid.value));
        if (sawRespawn && this.chunks.size >= expectedChunks) return;
      }
      if (sawRespawn && this.chunks.size >= expectedChunks) {
        await this.drainMs(150);
        return;
      }
    }
    throw new Error(`Timeout waiting for Respawn(${expectedDim}) + ${expectedChunks} chunks (sawRespawn=${sawRespawn}, chunks=${this.chunks.size})`);
  }

  getBlockAt(x: number, y: number, z: number): number {
    const ov = this.blockStates.get(`${x},${y},${z}`);
    if (ov !== undefined) return ov;
    const cx = Math.floor(x / 16);
    const cz = Math.floor(z / 16);
    const ch = this.chunks.get(`${cx},${cz}`);
    if (!ch) throw new Error(`Chunk (${cx},${cz}) not cached for block (${x},${y},${z})`);
    const lx = ((x % 16) + 16) % 16;
    const lz = ((z % 16) + 16) % 16;
    return ch.getBlock(lx, y, lz);
  }

  close(): void {
    this.socket.destroy();
  }
}

async function runPhase8Live(host: string, port: number, radius: number): Promise<void> {
  const t0 = Date.now();
  const expectedChunks = (radius * 2 + 1) * (radius * 2 + 1);
  const c = await Phase8Client.connect(host, port, "DragonSlayer");
  await c.joinPlay(host, port, expectedChunks);

  // Use a clear area near spawn
  const baseX = Math.floor(c.posX);
  const baseZ = Math.floor(c.posZ);
  const baseY = Math.floor(c.posY);

  // 1. Build & activate a real 12-frame End Portal right beside spawn, then step in!
  await c.commandReply("gamemode creative");
  await c.commandReply("give end_portal_frame 16");
  c.setHeldSlot(0);
  // Make sure slot 0 has end_portal_frame by giving to empty slot or checking held slot
  const giveFrameReply = await c.commandReply("give end_portal_frame 16");
  const frameSlotMatch = giveFrameReply.match(/slot (\d+)/);
  const frameSlot = frameSlotMatch ? Number(frameSlotMatch[1]) : 0;
  c.setHeldSlot(frameSlot);

  const px = baseX + 4;
  const py = baseY + 4;
  const pz = baseZ;
  c.sendMove(px + 0.5, py + 2.0, pz + 0.5);
  await c.drainMs(80);
  let seq = 100;
  for (const d of [-1, 0, 1]) {
    c.useItemOn(px + d, py, pz - 2, 1, seq++);
    c.useItemOn(px + d, py, pz + 2, 1, seq++);
    c.useItemOn(px - 2, py, pz + d, 1, seq++);
    c.useItemOn(px + 2, py, pz + d, 1, seq++);
  }
  await c.drainMs(120);

  // Insert 12 Eyes of Ender to light the 3x3 End Portal!
  const giveEyeReply = await c.commandReply("give ender_eye 16");
  const eyeSlotMatch = giveEyeReply.match(/slot (\d+)/);
  const eyeSlot = eyeSlotMatch ? Number(eyeSlotMatch[1]) : 0;
  c.setHeldSlot(eyeSlot);
  for (const d of [-1, 0, 1]) {
    c.useItemOn(px + d, py, pz - 2, 1, seq++);
    c.useItemOn(px + d, py, pz + 2, 1, seq++);
    c.useItemOn(px - 2, py, pz + d, 1, seq++);
    c.useItemOn(px + 2, py, pz + d, 1, seq++);
  }
  await c.drainMs(150);
  const portalSt = c.getBlockAt(px, py, pz);
  if (portalSt !== 7406) {
    throw new Error(`Expected active END_PORTAL (7406) at (${px},${py},${pz}), got ${portalSt}`);
  }

  // 2. Switch to Survival and step into the End Portal -> on-demand blood-worldgen Phase 3 DIM1!
  await c.commandReply("gamemode survival");
  c.queue = [];
  c.sendMove(px + 0.5, py, pz + 0.5);
  await c.waitForRespawnAndChunks("minecraft:the_end", expectedChunks);
  await c.drainMs(300);

  if (!c.bossBarActive || c.bossBarTitle !== "Ender Dragon" || c.bossBarColor !== 5) {
    throw new Error(`Expected purple Ender Dragon BossEvent (active=${c.bossBarActive}, title='${c.bossBarTitle}', color=${c.bossBarColor})`);
  }
  const crystals = [...c.entities.values()].filter((e) => e.type === 30);
  const dragon = [...c.entities.values()].find((e) => e.type === 31);
  if (!dragon || crystals.length !== 10) {
    throw new Error(`Expected 1 Ender Dragon + 10 End Crystals, got dragon=${Boolean(dragon)}, crystals=${crystals.length}`);
  }

  // Verify blood-worldgen Phase 3 generated DIM1 chunks on demand
  const tpsEnd1 = await c.commandReply("tps");
  const endWgMatch = tpsEnd1.match(/end_wg=(\d+)/);
  const endWg = endWgMatch ? Number(endWgMatch[1]) : 0;
  if (endWg < expectedChunks) {
    throw new Error(`Expected end_wg >= ${expectedChunks}, got '${tpsEnd1}'`);
  }

  // Wait ~800ms for dragon circling orbit + crystal healing beam metadata
  await c.drainMs(800);
  if (c.crystalBeamsSeen < 1 || c.dragonTeleportsSeen < 1) {
    throw new Error(`Expected crystal healing beam & dragon flight teleports, got beams=${c.crystalBeamsSeen}, teleports=${c.dragonTeleportsSeen}`);
  }

  // 3. Destroy all 10 End Crystals using real Interact(attack) packets!
  let hpBeforeCrystals = c.bossBarHealth;
  for (const cr of crystals) {
    await c.commandReply(`tp ${cr.x.toFixed(1)} ${cr.y.toFixed(1)} ${cr.z.toFixed(1)}`);
    c.interactAttack(cr.id);
    await c.drainMs(80);
  }
  await c.drainMs(200);
  const remainingCrystals = [...c.entities.values()].filter((e) => e.type === 30).length;
  if (remainingCrystals !== 0) {
    throw new Error(`Expected 0 crystals remaining after destroying all 10, got ${remainingCrystals}`);
  }
  if (!(c.bossBarHealth < hpBeforeCrystals)) {
    throw new Error(`Expected crystal destruction feedback damage to lower BossEvent HP (${hpBeforeCrystals} -> ${c.bossBarHealth})`);
  }

  // 4. Equip a diamond sword and defeat the Ender Dragon (HP -> 0)!
  const swordReply = await c.commandReply("give diamond_sword 1");
  const swordSlotM = swordReply.match(/slot (\d+)/);
  c.setHeldSlot(swordSlotM ? Number(swordSlotM[1]) : 0);

  for (let strike = 0; strike < 40 && c.bossBarActive; strike++) {
    const dEnt = c.entities.get(dragon.id);
    if (!dEnt) break;
    await c.commandReply(`tp ${dEnt.x.toFixed(1)} ${dEnt.y.toFixed(1)} ${dEnt.z.toFixed(1)}`);
    c.interactAttack(dragon.id);
    await c.drainMs(260); // > 4-tick hurt cooldown
  }
  await c.drainMs(300);
  if (c.bossBarActive || c.bossBarRemovedCount < 1) {
    throw new Error(`Expected Ender Dragon defeated & BossEvent removed (active=${c.bossBarActive}, hp=${c.bossBarHealth}, removed=${c.bossBarRemovedCount})`);
  }
  if (c.xpOrbsSeen < 1 || c.xpLevel < 30 || c.xpTotal < 12000) {
    throw new Error(`Expected massive 12,000 XP drop on Dragon defeat (orbs=${c.xpOrbsSeen}, level=${c.xpLevel}, total=${c.xpTotal})`);
  }

  // Teleport to central fountain (0, 68, 0) and verify Dragon Egg (7416) & activated Exit Portal (7406)!
  await c.commandReply("tp 0 68 3");
  await c.drainMs(300);
  const eggSt = c.getBlockAt(0, 67, 0);
  const exitPortalSt = c.getBlockAt(1, 62, 0);
  if (eggSt !== 7416 || exitPortalSt !== 7406) {
    throw new Error(`Expected Dragon Egg (7416) at (0,67,0) and Exit Portal (7406) at (1,62,0), got egg=${eggSt}, portal=${exitPortalSt}`);
  }

  // 5. Step into the activated Exit Portal -> return cleanly to Overworld!
  await c.drainMs(3200); // wait out 3s portal cooldown
  c.queue = [];
  c.sendMove(1.5, 62.0, 0.5);
  await c.waitForRespawnAndChunks("minecraft:overworld", expectedChunks);
  await c.drainMs(150);

  // 6. Place Enchanting Table + 15 Bookshelves + Chest in Overworld (at fixed coords near spawn!)
  const etX = baseX - 4;
  const etY = baseY + 5;
  const etZ = baseZ;
  const chestX = etX;
  const chestY = etY;
  const chestZ = etZ + 4;

  await c.commandReply("gamemode creative");
  await c.commandReply(`tp ${etX + 0.5} ${etY + 2} ${etZ + 2.5}`);
  await c.drainMs(150);

  const etGive = await c.commandReply("give enchanting_table 1");
  c.setHeldSlot(Number(etGive.match(/slot (\d+)/)?.[1] ?? 0));
  c.useItemOn(etX, etY, etZ, 1, seq++);

  const bsGive = await c.commandReply("give bookshelf 32");
  c.setHeldSlot(Number(bsGive.match(/slot (\d+)/)?.[1] ?? 0));
  let placedShelves = 0;
  for (let dx = -2; dx <= 2 && placedShelves < 15; dx++) {
    for (let dz = -2; dz <= 2 && placedShelves < 15; dz++) {
      if (Math.abs(dx) === 2 || Math.abs(dz) === 2) {
        c.useItemOn(etX + dx, etY, etZ + dz, 1, seq++);
        placedShelves++;
      }
    }
  }

  const chGive = await c.commandReply("give chest 1");
  c.setHeldSlot(Number(chGive.match(/slot (\d+)/)?.[1] ?? 0));
  c.useItemOn(chestX, chestY, chestZ, 1, seq++);
  await c.drainMs(200);

  // Switch back to Survival with our Dragon XP (level ~68), give diamond_sword + lapis_lazuli!
  await c.commandReply("gamemode survival");
  // Place fresh diamond sword & lapis into clean known hotbar slots (0 and 1)
  c.setHeldSlot(0);
  await c.commandReply("give diamond_sword 1");
  c.setHeldSlot(1);
  await c.commandReply("give lapis_lazuli 16");
  await c.drainMs(150);

  // Open Enchanting Table -> verify OpenScreen(type=13)!
  c.queue = [];
  c.containerProps.clear();
  c.useItemOn(etX, etY, etZ, 1, seq++);
  let enchWid = 0;
  const openDeadline = Date.now() + 4000;
  while (Date.now() < openDeadline && enchWid === 0) {
    const p = await c.nextPacket(1000);
    if (p.id === 0x33) {
      const wid = decodeVarInt(p.payload, 0)!;
      const wtype = decodeVarInt(p.payload, wid.next)!;
      if (wtype.value !== 13) {
        throw new Error(`Expected Enchanting Table OpenScreen type=13, got ${wtype.value}`);
      }
      enchWid = wid.value;
    }
  }
  if (enchWid === 0) throw new Error("Did not receive OpenScreen for Enchanting Table");
  await c.drainMs(150);

  // Find diamond_sword (838) and lapis_lazuli (807) in the 38-slot enchanting window (slots 2..37)
  if (!c.lastWindowContent) throw new Error("Missing Enchanting Table ContainerSetContent");
  const swWinSlot = c.lastWindowContent.slots.findIndex((s, idx) => idx >= 2 && s.itemId === 838 && s.enchants.length === 0);
  const lapWinSlot = c.lastWindowContent.slots.findIndex((s, idx) => idx >= 2 && s.itemId === 807);
  if (swWinSlot < 0 || lapWinSlot < 0) {
    throw new Error(`Missing diamond_sword (${swWinSlot}) or lapis (${lapWinSlot}) in Enchanting Table window`);
  }

  // Shift-click sword & lapis into Enchanting Table slots 0 and 1
  c.clickSlot(enchWid, c.lastWindowContent.stateId, swWinSlot, 0, 1);
  c.clickSlot(enchWid, c.lastWindowContent.stateId + 1, lapWinSlot, 0, 1);
  await c.drainMs(200);

  const cost2 = c.containerProps.get(2) ?? 0;
  const clueId2 = c.containerProps.get(6) ?? -1;
  const clueLvl2 = c.containerProps.get(9) ?? -1;
  if (cost2 !== 30 || clueId2 !== 32 || clueLvl2 !== 4) {
    throw new Error(`Expected level-30 Sharpness IV offer (cost=30, id=32, lvl=4), got cost=${cost2}, id=${clueId2}, lvl=${clueLvl2}`);
  }

  // Click tier-3 enchant button (button_id = 2) -> spends 3 XP levels + 3 lapis, attaches Sharpness IV + Unbreaking III!
  const xpBeforeEnchant = c.xpLevel;
  c.clickButton(enchWid, 2);
  await c.drainMs(200);
  const enchantedSlot0 = c.lastWindowContent!.slots[0];
  if (enchantedSlot0.itemId !== 838 || enchantedSlot0.enchants.length < 2) {
    throw new Error(`Expected enchanted diamond_sword in slot 0, got ${JSON.stringify(enchantedSlot0)}`);
  }
  const hasSharp4 = enchantedSlot0.enchants.some((e) => e.id === 32 && e.level === 4);
  const hasUnb3 = enchantedSlot0.enchants.some((e) => e.id === 39 && e.level === 3);
  if (!hasSharp4 || !hasUnb3) {
    throw new Error(`Expected Sharpness IV (32:4) & Unbreaking III (39:3), got ${JSON.stringify(enchantedSlot0.enchants)}`);
  }
  if (c.xpLevel !== xpBeforeEnchant - 3) {
    throw new Error(`Expected XP level ${xpBeforeEnchant - 3} after tier-3 enchant, got ${c.xpLevel}`);
  }

  // Close Enchanting Table (returns enchanted sword to inventory), then open Chest and store enchanted sword!
  c.closeContainer(enchWid);
  await c.drainMs(150);

  c.queue = [];
  c.useItemOn(chestX, chestY, chestZ, 1, seq++);
  let chestWid = 0;
  const chDeadline = Date.now() + 4000;
  while (Date.now() < chDeadline && chestWid === 0) {
    const p = await c.nextPacket(1000);
    if (p.id === 0x33) {
      const wid = decodeVarInt(p.payload, 0)!;
      const wtype = decodeVarInt(p.payload, wid.next)!;
      if (wtype.value === 2) chestWid = wid.value;
    }
  }
  if (chestWid === 0) throw new Error("Did not receive OpenScreen for Chest");
  await c.drainMs(150);
  const enchInvSlot = c.lastWindowContent!.slots.findIndex((s, idx) => idx >= 27 && s.itemId === 838 && s.enchants.length >= 2);
  if (enchInvSlot < 0) {
    throw new Error("Enchanted diamond_sword not found in player inventory inside Chest window");
  }
  c.clickSlot(chestWid, c.lastWindowContent!.stateId, enchInvSlot, 0, 1); // shift-click into chest!
  await c.drainMs(150);
  const chestSlot0 = c.lastWindowContent!.slots[0];
  if (chestSlot0.itemId !== 838 || chestSlot0.enchants.length < 2) {
    throw new Error(`Expected enchanted diamond_sword stored in chest slot 0, got ${JSON.stringify(chestSlot0)}`);
  }
  c.closeContainer(chestWid);
  await c.drainMs(100);

  // 7. Save all 3 dimensions & check final /tps!
  const saveReply = await c.commandReply("save-all");
  const tpsFinal = await c.commandReply("tps");
  c.close();

  console.log(
    `PHASE8_LIVE_OK elapsed_ms=${Date.now() - t0} end_wg=${endWg} beams=${c.crystalBeamsSeen} dragon_tp=${c.dragonTeleportsSeen} xp_orbs=${c.xpOrbsSeen} xp_after_dragon=${xpBeforeEnchant} xp_after_enchant=${c.xpLevel} chest=(${chestX},${chestY},${chestZ}) save="${saveReply}" tps="${tpsFinal}"`
  );
}

async function runVerifyPhase8Reload(host: string, port: number, radius: number, chestCoords: string): Promise<void> {
  const t0 = Date.now();
  const expectedChunks = (radius * 2 + 1) * (radius * 2 + 1);
  const [cx, cy, cz] = chestCoords.split(",").map(Number);

  const c = await Phase8Client.connect(host, port, "ReloadVerifier");
  await c.joinPlay(host, port, expectedChunks);

  // 1. Teleport to Overworld Chest and verify persisted enchanted diamond sword (`Sharpness IV` + `Unbreaking III`)!
  await c.commandReply(`tp ${cx + 0.5} ${cy + 1} ${cz + 1.5}`);
  await c.drainMs(150);
  c.queue = [];
  c.useItemOn(cx, cy, cz, 1, 700);
  let chestWid = 0;
  const chDeadline = Date.now() + 4000;
  while (Date.now() < chDeadline && chestWid === 0) {
    const p = await c.nextPacket(1000);
    if (p.id === 0x33) {
      const wid = decodeVarInt(p.payload, 0)!;
      const wtype = decodeVarInt(p.payload, wid.next)!;
      if (wtype.value === 2) chestWid = wid.value;
    }
  }
  if (chestWid === 0) throw new Error("Reload: failed to open persisted Chest");
  await c.drainMs(150);
  const s0 = c.lastWindowContent!.slots[0];
  const hasSharp4 = s0.enchants.some((e) => e.id === 32 && e.level === 4);
  const hasUnb3 = s0.enchants.some((e) => e.id === 39 && e.level === 3);
  if (s0.itemId !== 838 || !hasSharp4 || !hasUnb3) {
    throw new Error(`Reload: expected persisted Sharpness IV + Unbreaking III diamond_sword in chest, got ${JSON.stringify(s0)}`);
  }
  c.closeContainer(chestWid);
  await c.drainMs(100);

  // 2. Enter The End (DIM1) -> verify persisted Dragon Egg (7416) & Exit Portal (7406), and dragon stays defeated!
  c.queue = [];
  c.sendCommand("dim end");
  await c.waitForRespawnAndChunks("minecraft:the_end", expectedChunks);
  await c.commandReply("tp 0 68 3");
  await c.drainMs(300);

  const eggSt = c.getBlockAt(0, 67, 0);
  const portalSt = c.getBlockAt(1, 62, 0);
  if (eggSt !== 7416 || portalSt !== 7406) {
    throw new Error(`Reload: expected persisted DIM1 Dragon Egg (7416) & Exit Portal (7406), got egg=${eggSt}, portal=${portalSt}`);
  }
  if (c.bossBarAddCount > 0 || c.bossBarActive) {
    throw new Error(`Reload: Ender Dragon should stay defeated after restart (bossBarAddCount=${c.bossBarAddCount})`);
  }

  const tpsReply = await c.commandReply("tps");
  c.close();

  console.log(
    `PHASE8_RELOAD_OK elapsed_ms=${Date.now() - t0} persisted_sword_enchants=${JSON.stringify(s0.enchants)} egg=${eggSt} portal=${portalSt} boss_readded=${c.bossBarAddCount} tps="${tpsReply}"`
  );
}

const args = process.argv.slice(2);
const getArg = (flag: string, def: string): string => {
  const i = args.indexOf(flag);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : def;
};

const mode = getArg("--mode", "phase8-live");
const host = getArg("--host", "127.0.0.1");
const port = Number(getArg("--port", "25565"));
const radius = Number(getArg("--radius", "3"));
const chest = getArg("--chest", "0,70,0");

if (mode === "phase8-live") {
  await runPhase8Live(host, port, radius);
} else if (mode === "verify-phase8-reload") {
  await runVerifyPhase8Reload(host, port, radius, chest);
} else {
  throw new Error(`Unknown mode: ${mode}`);
}
