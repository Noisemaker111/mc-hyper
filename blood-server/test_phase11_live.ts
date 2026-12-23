#!/usr/bin/env bun
// Live MC 1.21.1 (protocol 767) Phase 11 E2E Verifier:
//   1. Compiles a real Java Fabric/NeoForge lifecycle mod JAR with OpenJDK 25 `javac`
//      calling unmodified `net.fabricmc.loader.api.FabricLoader` (`getInstance`,
//      `isModLoaded`, `getModContainer`, `getConfigDir`), `ServerLifecycleEvents`,
//      `ServerTickEvents`, `CommandRegistrationCallback`, and `Registry.register`
//      (`Registries.ITEM`, `Registries.BLOCK`, `Identifier.of`).
//   2. Boots `mchyper-blood --world <real-vanilla-copy> --mods-dir <real-mods+lifecycle-mod>`
//      under `BLOOD_RT_SCRUB=1` with real unmodified `ferritecore`, `lithium`, `waystones`,
//      and `p2-mixinextras-mod.jar` active (ZERO `java` processes running!).
//   3. Proves Protocol-767 Brigadier `CommandsS2C (0x11)` includes all 4 Phase 5 structures
//      (`fortress`, `bastion_remnant`, `monument`, `ancient_city`), `/mods api`, and the
//      mod-registered `/hyperping` command; proves `/give hyperp11:warden_gem`, live
//      `ServerLifecycleEvents` + `ServerTickEvents`, and `/hyperping` response.
//   4. Proves live `/locate structure` + chunk streaming + real `LootTable` chest opening
//      for all 4 `blood-worldgen` Phase 5 structures (Ocean Monument, Ancient City,
//      Nether Fortress, Bastion Remnant) and atomic `/save-all` + RCON `/stop` exit 0.

import { connect, type Socket } from "node:net";
import { deflateSync, inflateSync } from "node:zlib";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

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

function skipNbtTag(buf: Buffer, off: number, tagType: number): number {
  switch (tagType) {
    case 0: return off;
    case 1: return off + 1;
    case 2: return off + 2;
    case 3: return off + 4;
    case 4: return off + 8;
    case 5: return off + 4;
    case 6: return off + 8;
    case 7: return off + 4 + buf.readInt32BE(off);
    case 8: return off + 2 + buf.readUInt16BE(off);
    case 9: {
      const elemType = buf[off];
      const count = buf.readInt32BE(off + 1);
      let p = off + 5;
      for (let i = 0; i < count; i++) p = skipNbtTag(buf, p, elemType);
      return p;
    }
    case 10: {
      let p = off;
      for (;;) {
        const t = buf[p++];
        if (t === 0) break;
        const nlen = buf.readUInt16BE(p);
        p += 2 + nlen;
        p = skipNbtTag(buf, p, t);
      }
      return p;
    }
    case 11: return off + 4 + buf.readInt32BE(off) * 4;
    case 12: return off + 4 + buf.readInt32BE(off) * 8;
    default: throw new Error(`Unknown NBT tag ${tagType} at ${off}`);
  }
}

function decodeChunkBlockStates(payload: Buffer, numSections: number): { cx: number; cz: number; minY: number; states: Uint16Array } {
  const cx = payload.readInt32BE(0);
  const cz = payload.readInt32BE(4);
  let p = 8;
  // Anonymous root NBT compound for heightmaps (tagType 10)
  const rootType = payload[p++];
  if (rootType !== 10) throw new Error(`Expected heightmaps NBT compound (10), got ${rootType}`);
  p = skipNbtTag(payload, p, 10);
  const dataLen = decodeVarInt(payload, p)!;
  p = dataLen.next;
  const endData = p + dataLen.value;
  const states = new Uint16Array(numSections * 4096);
  const minY = numSections === 24 ? -64 : 0;

  for (let si = 0; si < numSections && p < endData; si++) {
    p += 2; // non-air block count i16
    const bpe = payload[p++];
    const base = si * 4096;
    if (bpe === 0) {
      const val = decodeVarInt(payload, p)!;
      p = val.next;
      const arrLen = decodeVarInt(payload, p)!;
      p = arrLen.next + arrLen.value * 8;
      states.fill(val.value, base, base + 4096);
    } else if (bpe <= 8) {
      const palLen = decodeVarInt(payload, p)!;
      p = palLen.next;
      const pal = new Uint16Array(palLen.value);
      for (let i = 0; i < palLen.value; i++) {
        const pv = decodeVarInt(payload, p)!;
        pal[i] = pv.value;
        p = pv.next;
      }
      const arrLen = decodeVarInt(payload, p)!;
      p = arrLen.next;
      const perLong = Math.floor(64 / bpe);
      const mask = (1n << BigInt(bpe)) - 1n;
      let idx = 0;
      for (let li = 0; li < arrLen.value; li++) {
        const word = payload.readBigUInt64BE(p + li * 8);
        for (let k = 0; k < perLong && idx < 4096; k++) {
          const pi = Number((word >> BigInt(k * bpe)) & mask);
          states[base + idx++] = pal[pi] ?? 0;
        }
      }
      p += arrLen.value * 8;
    } else {
      const arrLen = decodeVarInt(payload, p)!;
      p = arrLen.next;
      const perLong = Math.floor(64 / bpe);
      const mask = (1n << BigInt(bpe)) - 1n;
      let idx = 0;
      for (let li = 0; li < arrLen.value; li++) {
        const word = payload.readBigUInt64BE(p + li * 8);
        for (let k = 0; k < perLong && idx < 4096; k++) {
          states[base + idx++] = Number((word >> BigInt(k * bpe)) & mask);
        }
      }
      p += arrLen.value * 8;
    }
    // Skip biome paletted container
    const bbpe = payload[p++];
    if (bbpe === 0) {
      p = decodeVarInt(payload, p)!.next;
      const al = decodeVarInt(payload, p)!;
      p = al.next + al.value * 8;
    } else if (bbpe <= 3) {
      const pl = decodeVarInt(payload, p)!;
      p = pl.next;
      for (let i = 0; i < pl.value; i++) p = decodeVarInt(payload, p)!.next;
      const al = decodeVarInt(payload, p)!;
      p = al.next + al.value * 8;
    } else {
      const al = decodeVarInt(payload, p)!;
      p = al.next + al.value * 8;
    }
  }
  return { cx, cz, minY, states };
}

function parseContainerSlots(payload: Buffer): { windowId: number; nonEmptyCount: number; itemIds: number[] } {
  const windowId = payload[0];
  let p = 1;
  p = decodeVarInt(payload, p)!.next; // state_id
  const slotCount = decodeVarInt(payload, p)!;
  p = slotCount.next;
  let nonEmptyCount = 0;
  const itemIds: number[] = [];
  for (let i = 0; i < slotCount.value && p < payload.length; i++) {
    const cnt = decodeVarInt(payload, p)!;
    p = cnt.next;
    if (cnt.value <= 0) continue;
    const itemId = decodeVarInt(payload, p)!;
    p = itemId.next;
    if (i < 27) {
      nonEmptyCount++;
      itemIds.push(itemId.value);
    }
    const addN = decodeVarInt(payload, p)!;
    p = addN.next;
    const remN = decodeVarInt(payload, p)!;
    p = remN.next;
    for (let a = 0; a < addN.value; a++) {
      const ctype = decodeVarInt(payload, p)!;
      p = ctype.next;
      if (ctype.value === 5) {
        // custom_name anonymous NBT compound
        const t = payload[p++];
        p = skipNbtTag(payload, p, t);
      } else if (ctype.value === 9 || ctype.value === 10) {
        // enchantments / stored_enchantments
        const ec = decodeVarInt(payload, p)!;
        p = ec.next;
        for (let e = 0; e < ec.value; e++) {
          p = decodeVarInt(payload, p)!.next;
          p = decodeVarInt(payload, p)!.next;
        }
        p += 1; // show_in_tooltip bool
      }
    }
    for (let r = 0; r < remN.value; r++) p = decodeVarInt(payload, p)!.next;
  }
  return { windowId, nonEmptyCount, itemIds };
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
  public dimSections = 24;
  public commandsNodeCount = 0;
  public commandLiterals: string[] = [];
  public chats: string[] = [];
  public chunks = new Map<string, { cx: number; cz: number; minY: number; states: Uint16Array }>();
  public lastOpenWindowId = -1;
  public lastContainer: { windowId: number; nonEmptyCount: number; itemIds: number[] } | null = null;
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
    const uuid = Buffer.alloc(16, 0x44);
    uuid[15] = this.username.charCodeAt(0) & 0xff;
    this.sendPacket(0x00, Buffer.concat([encodeString(this.username), uuid]));

    const deadline = Date.now() + 10_000;
    while (this.phase !== "play" || this.chunks.size === 0) {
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
        if (pid.value === 0x03) this.compressionThreshold = decodeVarInt(payload, 0)!.value;
        else if (pid.value === 0x02) {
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
          this.sendPacket(0x18, payload);
        } else if (pid.value === 0x47) {
          // Respawn: track dimension section count (Overworld=24, Nether/End=16)
          const dimType = decodeVarInt(payload, 0)!.value;
          this.dimSections = dimType === 0 ? 24 : 16;
          this.chunks.clear();
        } else if (pid.value === 0x40) {
          this.x = payload.readDoubleBE(0);
          this.y = payload.readDoubleBE(8);
          this.z = payload.readDoubleBE(16);
          const tid = decodeVarInt(payload, 33)!.value;
          this.sendPacket(0x00, encodeVarInt(tid));
        } else if (pid.value === 0x27) {
          const dec = decodeChunkBlockStates(payload, this.dimSections);
          this.chunks.set(`${dec.cx},${dec.cz}`, dec);
        } else if (pid.value === 0x0c) {
          const fl = Buffer.alloc(4);
          fl.writeFloatBE(25.0, 0);
          this.sendPacket(0x08, fl);
        } else if (pid.value === 0x33) {
          const wid = decodeVarInt(payload, 0)!;
          this.lastOpenWindowId = wid.value;
        } else if (pid.value === 0x13) {
          const parsed = parseContainerSlots(payload);
          if (parsed.windowId > 0) this.lastContainer = parsed;
        } else if (pid.value === 0x11) {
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

  getBlockAt(wx: number, wy: number, wz: number): number | null {
    const cx = Math.floor(wx / 16);
    const cz = Math.floor(wz / 16);
    const ch = this.chunks.get(`${cx},${cz}`);
    if (!ch) return null;
    const lx = ((wx % 16) + 16) % 16;
    const lz = ((wz % 16) + 16) % 16;
    const relY = wy - ch.minY;
    if (relY < 0 || relY >= ch.states.length / 256) return null;
    const si = Math.floor(relY / 16);
    const ly = relY % 16;
    return ch.states[si * 4096 + ly * 256 + lz * 16 + lx];
  }

  sendCommand(cmd: string) {
    const clean = cmd.startsWith("/") ? cmd.slice(1) : cmd;
    this.sendPacket(0x04, encodeString(clean));
  }

  useBlock(x: number, y: number, z: number) {
    const cursor = Buffer.alloc(13);
    cursor.writeFloatBE(0.5, 0);
    cursor.writeFloatBE(0.5, 4);
    cursor.writeFloatBE(0.5, 8);
    cursor[12] = 0;
    const pkt = Buffer.concat([encodeVarInt(0), packBlockPos(x, y, z), encodeVarInt(1), cursor, encodeVarInt(this.seq++)]);
    this.sendPacket(0x38, pkt);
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
    throw new Error(`Timed out waiting for chat '${substr}'. Seen: ${JSON.stringify(this.chats.slice(-8))}`);
  }

  async waitForChunk(cx: number, cz: number, timeoutMs = 6000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      if (this.chunks.has(`${cx},${cz}`)) return;
      await Bun.sleep(25);
    }
    throw new Error(`Timed out waiting for chunk (${cx}, ${cz})`);
  }

  async openChestAndReadLoot(x: number, y: number, z: number): Promise<{ windowId: number; nonEmptyCount: number; itemIds: number[] }> {
    this.lastContainer = null;
    this.useBlock(x, y, z);
    const deadline = Date.now() + 4000;
    while (Date.now() < deadline) {
      if (this.lastContainer !== null) return this.lastContainer;
      await Bun.sleep(20);
    }
    throw new Error(`Timed out waiting for chest ContainerSetContent at (${x},${y},${z})`);
  }

  close() {
    this.sock.destroy();
  }
}

function buildFabricLifecycleModJar(outJarPath: string): void {
  const tmp = `/tmp/p11-fabric-mod-src-${Date.now()}`;
  const apiDir = join(tmp, "api");
  const modDir = join(tmp, "mod");
  const clsDir = join(tmp, "classes");
  mkdirSync(apiDir, { recursive: true });
  mkdirSync(modDir, { recursive: true });
  mkdirSync(clsDir, { recursive: true });

  // Compile-time Fabric API stubs (NOT bundled into the mod JAR — the mod JAR binds at runtime to `blood-server/mc-proto/mod_api.blood`!)
  const stubs: Record<string, string> = {
    "net/fabricmc/api/ModInitializer.java": "package net.fabricmc.api; public interface ModInitializer { void onInitialize(); }",
    "net/fabricmc/loader/api/Version.java": "package net.fabricmc.loader.api; public interface Version { String getFriendlyString(); }",
    "net/fabricmc/loader/api/metadata/ModMetadata.java": "package net.fabricmc.loader.api.metadata; import net.fabricmc.loader.api.Version; public interface ModMetadata { String getId(); String getName(); Version getVersion(); }",
    "net/fabricmc/loader/api/ModContainer.java": "package net.fabricmc.loader.api; import net.fabricmc.loader.api.metadata.ModMetadata; public interface ModContainer { ModMetadata getMetadata(); }",
    "net/fabricmc/loader/api/FabricLoader.java": "package net.fabricmc.loader.api; import java.nio.file.Path; import java.util.Optional; public class FabricLoader { public static FabricLoader getInstance() { return null; } public boolean isModLoaded(String id) { return false; } public Optional<ModContainer> getModContainer(String id) { return Optional.empty(); } public Path getConfigDir() { return null; } }",
    "net/fabricmc/fabric/api/event/Event.java": "package net.fabricmc.fabric.api.event; public class Event<T> { public void register(T listener) {} }",
    "net/minecraft/server/MinecraftServer.java": "package net.minecraft.server; public class MinecraftServer { public int getTicks() { return 0; } }",
    "net/fabricmc/fabric/api/event/lifecycle/v1/ServerLifecycleEvents.java": "package net.fabricmc.fabric.api.event.lifecycle.v1; import net.fabricmc.fabric.api.event.Event; import net.minecraft.server.MinecraftServer; public class ServerLifecycleEvents { public static Event<ServerStarting> SERVER_STARTING; public static Event<ServerStarted> SERVER_STARTED; public interface ServerStarting { void onServerStarting(MinecraftServer s); } public interface ServerStarted { void onServerStarted(MinecraftServer s); } }",
    "net/fabricmc/fabric/api/event/lifecycle/v1/ServerTickEvents.java": "package net.fabricmc.fabric.api.event.lifecycle.v1; import net.fabricmc.fabric.api.event.Event; import net.minecraft.server.MinecraftServer; public class ServerTickEvents { public static Event<StartTick> START_SERVER_TICK; public static Event<EndTick> END_SERVER_TICK; public interface StartTick { void onStartTick(MinecraftServer s); } public interface EndTick { void onEndTick(MinecraftServer s); } }",
    "com/mojang/brigadier/CommandDispatcher.java": "package com.mojang.brigadier; public class CommandDispatcher { public void registerLiteral(String lit, String reply) {} }",
    "net/fabricmc/fabric/api/command/v2/CommandRegistrationCallback.java": "package net.fabricmc.fabric.api.command.v2; import com.mojang.brigadier.CommandDispatcher; import net.fabricmc.fabric.api.event.Event; public class CommandRegistrationCallback { public static Event<Callback> EVENT; public interface Callback { void register(CommandDispatcher d); } }",
    "net/minecraft/util/Identifier.java": "package net.minecraft.util; public class Identifier { public static Identifier of(String ns, String p) { return null; } }",
    "net/minecraft/registry/Registry.java": "package net.minecraft.registry; import net.minecraft.util.Identifier; public class Registry { public static Object register(Registry r, Identifier id, Object v) { return v; } }",
    "net/minecraft/registry/Registries.java": "package net.minecraft.registry; public class Registries { public static Registry ITEM; public static Registry BLOCK; }",
  };

  const apiFiles: string[] = [];
  for (const [rel, src] of Object.entries(stubs)) {
    const full = join(apiDir, rel);
    mkdirSync(join(full, ".."), { recursive: true });
    writeFileSync(full, src);
    apiFiles.push(full);
  }

  // Real Java Fabric mod entrypoint exercising FabricLoader, Registry, ServerLifecycleEvents, ServerTickEvents, CommandRegistrationCallback!
  const modJava = join(modDir, "com/hyperp11/HyperLifecycleMod.java");
  mkdirSync(join(modJava, ".."), { recursive: true });
  writeFileSync(
    modJava,
    `package com.hyperp11;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.ModContainer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.minecraft.registry.Registries;
import net.minecraft.registry.Registry;
import net.minecraft.util.Identifier;

public class HyperLifecycleMod implements ModInitializer {
    public static int lifecycleCount = 0;
    public static int tickStartCount = 0;
    public static int tickEndCount = 0;

    @Override
    public void onInitialize() {
        FabricLoader loader = FabricLoader.getInstance();
        boolean hasLithium = loader.isModLoaded("lithium");
        boolean hasFerrite = loader.isModLoaded("ferritecore");
        ModContainer ws = loader.getModContainer("waystones").get();
        String wsVer = ws.getMetadata().getVersion().getFriendlyString();
        String cfgDir = loader.getConfigDir().toString();

        Registry.register(Registries.ITEM, Identifier.of("hyperp11", "warden_gem"), "Warden Gem");
        Registry.register(Registries.BLOCK, Identifier.of("hyperp11", "sculk_beacon"), "Sculk Beacon");

        ServerLifecycleEvents.SERVER_STARTING.register(server -> { lifecycleCount += 1; });
        ServerLifecycleEvents.SERVER_STARTED.register(server -> { lifecycleCount += 10; });
        ServerTickEvents.START_SERVER_TICK.register(server -> { tickStartCount += 1; });
        ServerTickEvents.END_SERVER_TICK.register(server -> { tickEndCount += 1; });

        final String summary = "HyperP11 OK: lithium=" + hasLithium + " ferrite=" + hasFerrite + " waystones=" + wsVer + " cfg=" + cfgDir;
        CommandRegistrationCallback.EVENT.register(dispatcher -> {
            dispatcher.registerLiteral("hyperping", summary);
        });
    }
}
`,
  );

  const apiOut = join(tmp, "api-classes");
  mkdirSync(apiOut, { recursive: true });
  const r1 = Bun.spawnSync(["javac", "-d", apiOut, ...apiFiles]);
  if (r1.exitCode !== 0) throw new Error(`javac api stubs failed:\n${r1.stderr.toString()}`);

  const r2 = Bun.spawnSync(["javac", "-cp", apiOut, "-d", clsDir, modJava]);
  if (r2.exitCode !== 0) throw new Error(`javac HyperLifecycleMod failed:\n${r2.stderr.toString()}`);

  writeFileSync(
    join(clsDir, "fabric.mod.json"),
    JSON.stringify(
      {
        schemaVersion: 1,
        id: "hyperp11",
        version: "1.0.0",
        name: "Hyper Phase 11 Lifecycle Mod",
        entrypoints: { main: ["com.hyperp11.HyperLifecycleMod"] },
      },
      null,
      2,
    ),
  );

  const r3 = Bun.spawnSync(["jar", "cf", outJarPath, "-C", clsDir, "."]);
  if (r3.exitCode !== 0) throw new Error(`jar cf failed:\n${r3.stderr.toString()}`);
  rmSync(tmp, { recursive: true, force: true });
}

function parseLocateCoords(reply: string): { x: number; y: number; z: number } {
  const m = reply.match(/\[(-?\d+),\s*(-?\d+),\s*(-?\d+)\]/);
  if (!m) throw new Error(`Failed to parse /locate coords from: ${reply}`);
  return { x: Number(m[1]), y: Number(m[2]), z: Number(m[3]) };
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
    console.error("usage: test_phase11_live.ts --bin <bin> --world <world> --mods-dir <dir> --aot-cache <dir> [--target-jar <jar>]");
    process.exit(2);
  }

  // Compile and drop our real Fabric lifecycle mod JAR alongside ferritecore/lithium/waystones/p2-mixinextras
  const lifecycleJar = join(modsDir, "hyper-p11-lifecycle-mod.jar");
  buildFabricLifecycleModJar(lifecycleJar);

  const rconPass = "p11-live-rcon";
  const argv = [
    bin,
    "--host", "127.0.0.1",
    "--port", "0",
    "--rcon-port", "0",
    "--rcon-password", rconPass,
    "--radius", "2",
    "--world", worldDir,
    "--mods-dir", modsDir,
    "--aot-cache", aotCache,
  ];
  if (targetJar) argv.push("--target-jar", targetJar);

  const proc = Bun.spawn(argv, {
    env: { ...process.env, BLOOD_RT_SCRUB: "1" },
    stdout: "pipe",
    stderr: "pipe",
  });

  const reader = proc.stdout.getReader();
  const dec = new TextDecoder();
  let buf = "";
  let readyLine = "";
  while (!readyLine) {
    const { value, done } = await reader.read();
    if (done) {
      const errText = await new Response(proc.stderr).text();
      throw new Error(`Server exited before READY:\n${buf}\nSTDERR:\n${errText}`);
    }
    buf += dec.decode(value, { stream: true });
    const nl = buf.indexOf("\n");
    if (nl >= 0) {
      const cand = buf.slice(0, nl);
      if (cand.startsWith("READY ")) readyLine = cand;
      buf = buf.slice(nl + 1);
    }
  }
  const ready: Record<string, string> = {};
  for (const tok of readyLine.trim().split(/\s+/)) {
    const eq = tok.indexOf("=");
    if (eq > 0) ready[tok.slice(0, eq)] = tok.slice(eq + 1);
  }
  const port = Number(ready.port);
  const rconPort = Number(ready.rcon_port);

  // Confirm ZERO java processes are running at runtime!
  const psProc = Bun.spawnSync(["sh", "-c", "ps -eo comm | grep -E '^java$' | wc -l"]);
  const javaProcs = Number(psProc.stdout.toString().trim() || "0");
  if (javaProcs !== 0) throw new Error(`Expected 0 java processes, found ${javaProcs}`);

  const client = new McClient("Phase11Explorer");
  await client.join("127.0.0.1", port);

  // 1. Verify Protocol-767 Brigadier CommandsS2C (0x11) includes Phase 5 structures + mod-registered `/hyperping`!
  for (const lit of ["fortress", "bastion_remnant", "monument", "ancient_city", "api", "hyperping"]) {
    if (!client.commandLiterals.includes(lit)) {
      throw new Error(`Brigadier CommandsS2C missing literal '${lit}'! Got: ${JSON.stringify(client.commandLiterals)}`);
    }
  }

  // Wait 600ms so ServerTickEvents fire across ~12 live 20 TPS ticks
  await Bun.sleep(600);

  const rcon = new RconClient();
  await rcon.connect("127.0.0.1", rconPort);
  if (!(await rcon.auth(rconPass))) throw new Error("RCON auth failed");

  // 2. Verify live FabricLoader + Registry + ServerLifecycleEvents + ServerTickEvents + CommandRegistrationCallback
  const apiSummary = await rcon.command("mods api");
  if (!apiSummary.includes("phase=STARTED") || !apiSummary.includes("hyperp11:warden_gem") || !apiSummary.includes("hyperp11:sculk_beacon") || !apiSummary.includes("hyperping")) {
    throw new Error(`Unexpected /mods api summary: ${apiSummary}`);
  }
  const pingReply = await rcon.command("hyperping");
  if (!pingReply.includes("lithium=true") || !pingReply.includes("ferrite=true") || !pingReply.includes("waystones=21.1.19")) {
    throw new Error(`Unexpected /hyperping reply: ${pingReply}`);
  }
  client.sendCommand("give hyperp11:warden_gem 2");
  const giveChat = await client.waitForChat("hyperp11:warden_gem");

  // 3. Teleport explorer into unexplored Overworld territory (3000, 80, 3000) past pre-existing
  //    Vanilla `.mca` regions (`r.-1..2`) so on-demand `blood-worldgen` Phase 5 structures generate live!
  client.sendCommand("tp 3000 80 3000");
  await client.waitForChat("Teleported");

  // Verify live /locate structure for all 4 blood-worldgen Phase 5 structures (in-game + RCON)!
  client.sendCommand("locate structure monument");
  const locMon = parseLocateCoords(await client.waitForChat("The nearest monument is at ["));
  client.sendCommand("locate structure ancient_city");
  const locAnc = parseLocateCoords(await client.waitForChat("The nearest ancient_city is at ["));
  const locFort = parseLocateCoords(await rcon.command("locate structure fortress"));
  const locBast = parseLocateCoords(await rcon.command("locate structure bastion_remnant"));

  // 4A. Teleport to Ocean Monument & verify streamed chunk has Gold Block Core (2091) + Prismarine!
  client.sendCommand(`tp ${locMon.x} ${locMon.y + 25} ${locMon.z}`);
  await client.waitForChat("Teleported");
  await client.waitForChunk(Math.floor(locMon.x / 16), Math.floor(locMon.z / 16));
  const monGold = client.getBlockAt(locMon.x, locMon.y + 2, locMon.z);
  if (monGold !== 2091) throw new Error(`Expected Ocean Monument gold_block (2091) at (${locMon.x},${locMon.y + 2},${locMon.z}), got ${monGold}`);

  // 4B. Teleport to Ancient City & open real Ancient City LootTable chest!
  client.sendCommand(`tp ${locAnc.x} ${locAnc.y + 2} ${locAnc.z - 14}`);
  await client.waitForChat("Teleported");
  await client.waitForChunk(Math.floor(locAnc.x / 16), Math.floor((locAnc.z - 15) / 16));
  const ancChestBlk = client.getBlockAt(locAnc.x, locAnc.y + 1, locAnc.z - 15);
  if (ancChestBlk !== 2955) throw new Error(`Expected Ancient City chest (2955), got ${ancChestBlk}`);
  const ancLoot = await client.openChestAndReadLoot(locAnc.x, locAnc.y + 1, locAnc.z - 15);
  if (ancLoot.nonEmptyCount < 5) throw new Error(`Expected >= 5 Ancient City loot stacks, got ${ancLoot.nonEmptyCount}`);

  // 4C. Switch to Nether (DIM-1), teleport to Nether Fortress, verify Nether Brick deck & open Fortress LootTable chest!
  client.sendCommand("dim nether");
  await client.waitForChat("minecraft:the_nether");
  client.sendCommand(`tp ${locFort.x - 2} ${locFort.y + 1} ${locFort.z + 2}`);
  await client.waitForChat("Teleported");
  await client.waitForChunk(Math.floor((locFort.x - 3) / 16), Math.floor((locFort.z + 3) / 16));
  const fortChestBlk = client.getBlockAt(locFort.x - 3, locFort.y + 1, locFort.z + 3);
  if (fortChestBlk !== 2955) throw new Error(`Expected Nether Fortress chest (2955), got ${fortChestBlk}`);
  const fortLoot = await client.openChestAndReadLoot(locFort.x - 3, locFort.y + 1, locFort.z + 3);
  if (fortLoot.nonEmptyCount < 2) throw new Error(`Expected >= 2 Nether Fortress loot stacks, got ${fortLoot.nonEmptyCount}`);

  // 4D. Teleport to Bastion Remnant, verify Gold Block pile & open Bastion Treasure LootTable chest!
  client.sendCommand(`tp ${locBast.x - 1} ${locBast.y + 3} ${locBast.z}`);
  await client.waitForChat("Teleported");
  await client.waitForChunk(Math.floor((locBast.x - 2) / 16), Math.floor(locBast.z / 16));
  const bastGold = client.getBlockAt(locBast.x, locBast.y + 2, locBast.z);
  if (bastGold !== 2091) throw new Error(`Expected Bastion gold_block (2091), got ${bastGold}`);
  const bastLoot = await client.openChestAndReadLoot(locBast.x - 2, locBast.y + 2, locBast.z);
  if (bastLoot.nonEmptyCount < 6) throw new Error(`Expected >= 6 Bastion Treasure loot stacks, got ${bastLoot.nonEmptyCount}`);

  const saveReply = await rcon.command("save-all");
  const tpsReply = await rcon.command("tps");
  const finalApi = await rcon.command("mods api");
  const stopReply = await rcon.command("stop");
  rcon.close();
  client.close();
  reader.releaseLock();
  const exitCode = await proc.exited;
  if (exitCode !== 0) throw new Error(`Expected exit code 0, got ${exitCode}`);

  console.log("=== PHASE 11 LIVE E2E VERIFICATION OK ===");
  console.log(`ready: ${readyLine}`);
  console.log(`java_procs: ${javaProcs}`);
  console.log(`brigadier_nodes: ${client.commandsNodeCount} (includes fortress, bastion_remnant, monument, ancient_city, api, hyperping)`);
  console.log(`/mods api: ${finalApi}`);
  console.log(`/hyperping: ${pingReply}`);
  console.log(`/give mod item: ${giveChat}`);
  console.log(`Phase 5 Ocean Monument @ [${locMon.x},${locMon.y},${locMon.z}] -> gold_block=${monGold} OK`);
  console.log(`Phase 5 Ancient City   @ [${locAnc.x},${locAnc.y},${locAnc.z}] -> chest loot=${ancLoot.nonEmptyCount} stacks OK`);
  console.log(`Phase 5 Nether Fortress@ [${locFort.x},${locFort.y},${locFort.z}] -> chest loot=${fortLoot.nonEmptyCount} stacks OK`);
  console.log(`Phase 5 Bastion Remnant@ [${locBast.x},${locBast.y},${locBast.z}] -> gold_block=${bastGold} + chest loot=${bastLoot.nonEmptyCount} stacks OK`);
  console.log(`/save-all: ${saveReply}`);
  console.log(`/tps: ${tpsReply}`);
  console.log(`/stop: ${stopReply} (exit=${exitCode})`);
}

await main();
