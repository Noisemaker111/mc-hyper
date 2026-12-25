// Headless multi-protocol (767 = 1.21.1, 763 = 1.20.1 + FML3, 340 = 1.12.2 + FML) TCP wire probe.
import { deflateSync, inflateSync } from "node:zlib";

export const PROTOCOL_1_21_1 = 767;
export const PROTOCOL_1_20_1 = 763;
export const PROTOCOL_1_12_2 = 340;
export const PROTOCOL = PROTOCOL_1_21_1;
export const FML_HANDSHAKE_MARKER = "\0FML\0";
export const FML3_HANDSHAKE_MARKER = "\0FML3\0";
const MAX_FRAME = 2_097_152;
const MAX_STRING_BYTES = 32_767;

export type SupportedProtocol = 767 | 763 | 340;

export class ArgError extends Error {}
export class ProbeError extends Error {}

export function encodeVarInt(value: number): Buffer {
  const out: number[] = [];
  let v = value >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return Buffer.from(out);
}

export function decodeVarInt(buf: Buffer | Uint8Array, offset = 0): { value: number; next: number } {
  let result = 0;
  for (let i = 0; i < 5; i++) {
    if (offset + i >= buf.length) throw new ProbeError("truncated varint");
    const b = buf[offset + i];
    result |= (b & 0x7f) << (7 * i);
    if ((b & 0x80) === 0) return { value: result | 0, next: offset + i + 1 };
  }
  throw new ProbeError("varint too long");
}

export function encodeString(s: string): Buffer {
  const data = Buffer.from(s, "utf8");
  return Buffer.concat([encodeVarInt(data.length), data]);
}

export function readString(buf: Buffer, offset: number): { value: string; next: number } {
  const len = decodeVarInt(buf, offset);
  if (len.value < 0 || len.value > MAX_STRING_BYTES || len.next + len.value > buf.length) {
    throw new ProbeError("truncated string");
  }
  return { value: buf.toString("utf8", len.next, len.next + len.value), next: len.next + len.value };
}

function readU8(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset >= buf.length) throw new ProbeError(`truncated ${label}`);
  return { value: buf.readUInt8(offset), next: offset + 1 };
}

function readI8(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset >= buf.length) throw new ProbeError(`truncated ${label}`);
  return { value: buf.readInt8(offset), next: offset + 1 };
}

function readBool(buf: Buffer, offset: number, label: string): { value: boolean; next: number } {
  const b = readU8(buf, offset, label);
  if (b.value !== 0 && b.value !== 1) throw new ProbeError(`invalid boolean in ${label}: ${b.value}`);
  return { value: b.value === 1, next: b.next };
}

function readU16(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset + 2 > buf.length) throw new ProbeError(`truncated ${label}`);
  return { value: buf.readUInt16BE(offset), next: offset + 2 };
}

function readI32(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset + 4 > buf.length) throw new ProbeError(`truncated ${label}`);
  return { value: buf.readInt32BE(offset), next: offset + 4 };
}

function readI64(buf: Buffer, offset: number, label: string): { value: bigint; next: number } {
  if (offset + 8 > buf.length) throw new ProbeError(`truncated ${label}`);
  return { value: buf.readBigInt64BE(offset), next: offset + 8 };
}

function readFiniteF32(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset + 4 > buf.length) throw new ProbeError(`truncated ${label}`);
  const value = buf.readFloatBE(offset);
  if (!Number.isFinite(value)) throw new ProbeError(`non-finite float in ${label}`);
  return { value, next: offset + 4 };
}

function readFiniteF64(buf: Buffer, offset: number, label: string): { value: number; next: number } {
  if (offset + 8 > buf.length) throw new ProbeError(`truncated ${label}`);
  const value = buf.readDoubleBE(offset);
  if (!Number.isFinite(value)) throw new ProbeError(`non-finite double in ${label}`);
  return { value, next: offset + 8 };
}

export function ensureConsumed(buf: Buffer, offset: number, label: string): void {
  if (offset !== buf.length) throw new ProbeError(`trailing bytes in ${label}: ${buf.length - offset}`);
}

export type BlockPos = { x: number; y: number; z: number };

function signExtend(raw: number, bits: number): number {
  const signBit = 1 << (bits - 1);
  const mask = (1 << bits) - 1;
  return (raw & signBit) !== 0 ? (raw | ~mask) : raw;
}

export function packBlockPos112(pos: BlockPos): bigint {
  const x = BigInt(pos.x & 0x3ff_ffff);
  const y = BigInt(pos.y & 0xfff);
  const z = BigInt(pos.z & 0x3ff_ffff);
  return BigInt.asIntN(64, (x << 38n) | (y << 26n) | z);
}

export function unpackBlockPos112(packed: bigint): BlockPos {
  const u = BigInt.asUintN(64, packed);
  return {
    x: signExtend(Number((u >> 38n) & 0x3ff_ffffn), 26),
    y: signExtend(Number((u >> 26n) & 0xfffn), 12),
    z: signExtend(Number(u & 0x3ff_ffffn), 26),
  };
}

export function packBlockPos1211(pos: BlockPos): bigint {
  const x = BigInt(pos.x & 0x3ff_ffff);
  const z = BigInt(pos.z & 0x3ff_ffff);
  const y = BigInt(pos.y & 0xfff);
  return BigInt.asIntN(64, (x << 38n) | (z << 12n) | y);
}

export function unpackBlockPos1211(packed: bigint): BlockPos {
  const u = BigInt.asUintN(64, packed);
  return {
    x: signExtend(Number((u >> 38n) & 0x3ff_ffffn), 26),
    z: signExtend(Number((u >> 12n) & 0x3ff_ffffn), 26),
    y: signExtend(Number(u & 0xfffn), 12),
  };
}

export type Packet = { id: number; payload: Buffer };

/** Length-prefixed framing with optional threshold compression. */
export class FrameCodec {
  threshold: number | null = null;
  private buf: Buffer = Buffer.alloc(0);

  encodePacket(id: number, payload: Buffer = Buffer.alloc(0)): Buffer {
    const body = Buffer.concat([encodeVarInt(id), payload]);
    if (this.threshold === null) return Buffer.concat([encodeVarInt(body.length), body]);
    if (body.length < this.threshold) {
      const inner = Buffer.concat([encodeVarInt(0), body]);
      return Buffer.concat([encodeVarInt(inner.length), inner]);
    }
    const inner = Buffer.concat([encodeVarInt(body.length), deflateSync(body)]);
    return Buffer.concat([encodeVarInt(inner.length), inner]);
  }

  /** Parse exactly one frame from `buf` under the current threshold; null if incomplete. */
  decodeOne(buf: Buffer): { packet: Packet; rest: Buffer } | null {
    let lenInfo: { value: number; next: number };
    try {
      lenInfo = decodeVarInt(buf, 0);
    } catch (e) {
      if (e instanceof ProbeError && e.message === "truncated varint") return null;
      throw e;
    }
    if (lenInfo.value < 0 || lenInfo.value > MAX_FRAME) throw new ProbeError(`bad frame length ${lenInfo.value}`);
    if (buf.length < lenInfo.next + lenInfo.value) return null;
    const frame = buf.subarray(lenInfo.next, lenInfo.next + lenInfo.value);
    const rest = buf.subarray(lenInfo.next + lenInfo.value);
    let body: Buffer = frame;
    if (this.threshold !== null) {
      const dataLen = decodeVarInt(frame, 0);
      if (dataLen.value < 0) throw new ProbeError("bad data length");
      if (dataLen.value === 0) body = frame.subarray(dataLen.next);
      else {
        try {
          body = inflateSync(frame.subarray(dataLen.next));
        } catch {
          throw new ProbeError("inflate failed");
        }
        if (body.length !== dataLen.value) throw new ProbeError("decompressed length mismatch");
      }
    }
    if (body.length === 0) throw new ProbeError("empty frame");
    const id = decodeVarInt(body, 0);
    return { packet: { id: id.value, payload: Buffer.from(body.subarray(id.next)) }, rest };
  }

  feed(chunk: Buffer): Packet[] {
    this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
    const packets: Packet[] = [];
    for (;;) {
      const decoded = this.decodeOne(this.buf);
      if (!decoded) return packets;
      this.buf = decoded.rest;
      packets.push(decoded.packet);
    }
  }
}

export function flattenText(node: unknown): string {
  if (typeof node === "string") return node;
  if (Array.isArray(node)) return node.map(flattenText).join("");
  if (node && typeof node === "object") {
    const o = node as Record<string, unknown>;
    return flattenText(o.text ?? "") + flattenText(o.extra ?? []);
  }
  return "";
}

export function extractSystemChatText(payload: Buffer): string {
  // JSON-string form starts with a length varint whose bytes are text;
  // the network-NBT form starts with a 0x0A compound tag, scanned below.
  if (payload[0] !== 0x0a) {
    try {
      const s = readString(payload, 0);
      if (s.value) return s.value;
    } catch { /* fall through to scan */ }
  }
  const text = payload.toString("utf8");
  const runs = text.match(/[\x20-\x7e\n§]{4,}/g) ?? []; // a chat message can hold several lines and § colours
  runs.sort((a, b) => b.length - a.length);
  return runs[0] ?? "";
}

export function i64(v: bigint): Buffer {
  const b = Buffer.alloc(8);
  b.writeBigInt64BE(v, 0);
  return b;
}

// --- Handshake & PlayerPosLook Shared Helpers ---

function encodeMarkedHandshake(
  protocol: number,
  marker: string,
  host: string,
  port: number,
  nextState: number,
  marked: boolean,
): Buffer {
  const addr = marked && !host.includes(marker) ? `${host}${marker}` : host;
  const portBuf = Buffer.alloc(2);
  portBuf.writeUInt16BE(port, 0);
  return Buffer.concat([encodeVarInt(protocol), encodeString(addr), portBuf, encodeVarInt(nextState)]);
}

function decodeMarkedHandshake(
  marker: string,
  label: string,
  payload: Buffer,
): {
  protocolVersion: number;
  serverAddress: string;
  cleanHost: string;
  marked: boolean;
  port: number;
  nextState: number;
} {
  const proto = decodeVarInt(payload, 0);
  const addr = readString(payload, proto.next);
  if (addr.next + 2 > payload.length) throw new ProbeError(`truncated ${label} port`);
  const port = payload.readUInt16BE(addr.next);
  const next = decodeVarInt(payload, addr.next + 2);
  ensureConsumed(payload, next.next, label);
  const marked = addr.value.includes(marker);
  const cleanHost = marked ? addr.value.split(marker)[0] : addr.value;
  return { protocolVersion: proto.value, serverAddress: addr.value, cleanHost, marked, port, nextState: next.value };
}

function decodePlayerPosLookFields(payload: Buffer, label: string): PlayerPosLook112 {
  const x = readFiniteF64(payload, 0, `${label} x`);
  const y = readFiniteF64(payload, x.next, `${label} y`);
  const z = readFiniteF64(payload, y.next, `${label} z`);
  const yaw = readFiniteF32(payload, z.next, `${label} yaw`);
  const pitch = readFiniteF32(payload, yaw.next, `${label} pitch`);
  const flags = readU8(payload, pitch.next, `${label} flags`);
  const teleportId = decodeVarInt(payload, flags.next);
  ensureConsumed(payload, teleportId.next, label);
  return {
    x: x.value,
    y: y.value,
    z: z.value,
    yaw: yaw.value,
    pitch: pitch.value,
    flags: flags.value,
    teleportId: teleportId.value,
  };
}

// --- 1.12.2 (Protocol 340) Wire Codecs ---

export function encode112Handshake(host: string, port: number, nextState: number, fml = false): Buffer {
  return encodeMarkedHandshake(PROTOCOL_1_12_2, FML_HANDSHAKE_MARKER, host, port, nextState, fml);
}

export function decode112Handshake(payload: Buffer): {
  protocolVersion: number;
  serverAddress: string;
  cleanHost: string;
  fml: boolean;
  port: number;
  nextState: number;
} {
  const { marked, ...rest } = decodeMarkedHandshake(FML_HANDSHAKE_MARKER, "1.12.2 Handshake", payload);
  return { ...rest, fml: marked };
}

export function encode112LoginStart(username: string): Buffer {
  return encodeString(username);
}

export function decode112LoginSuccess(payload: Buffer): { uuid: string; username: string } {
  const uuid = readString(payload, 0);
  const username = readString(payload, uuid.next);
  ensureConsumed(payload, username.next, "1.12.2 LoginSuccess");
  if (!uuid.value || !username.value) throw new ProbeError("empty uuid or username in 1.12.2 LoginSuccess");
  return { uuid: uuid.value, username: username.value };
}

export type JoinGame112 = {
  entityId: number;
  gamemode: number;
  dimension: number;
  difficulty: number;
  maxPlayers: number;
  levelType: string;
  reducedDebugInfo: boolean;
};

export function decode112JoinGame(payload: Buffer): JoinGame112 {
  const entityId = readI32(payload, 0, "1.12.2 JoinGame entityId");
  const gamemode = readU8(payload, entityId.next, "1.12.2 JoinGame gamemode");
  const dimension = readI32(payload, gamemode.next, "1.12.2 JoinGame dimension");
  const difficulty = readU8(payload, dimension.next, "1.12.2 JoinGame difficulty");
  const maxPlayers = readU8(payload, difficulty.next, "1.12.2 JoinGame maxPlayers");
  const levelType = readString(payload, maxPlayers.next);
  const reducedDebugInfo = readBool(payload, levelType.next, "1.12.2 JoinGame reducedDebugInfo");
  ensureConsumed(payload, reducedDebugInfo.next, "1.12.2 JoinGame");
  return {
    entityId: entityId.value,
    gamemode: gamemode.value,
    dimension: dimension.value,
    difficulty: difficulty.value,
    maxPlayers: maxPlayers.value,
    levelType: levelType.value,
    reducedDebugInfo: reducedDebugInfo.value,
  };
}

export function decode112SpawnPosition(payload: Buffer): BlockPos {
  const packed = readI64(payload, 0, "1.12.2 SpawnPosition");
  ensureConsumed(payload, packed.next, "1.12.2 SpawnPosition");
  return unpackBlockPos112(packed.value);
}

export type PlayerPosLook112 = {
  x: number;
  y: number;
  z: number;
  yaw: number;
  pitch: number;
  flags: number;
  teleportId: number;
};

export function decode112PlayerPosLook(payload: Buffer): PlayerPosLook112 {
  return decodePlayerPosLookFields(payload, "1.12.2 PlayerPosLook");
}

export function decode112KeepAlive(payload: Buffer): bigint {
  const id = readI64(payload, 0, "1.12.2 KeepAlive");
  ensureConsumed(payload, id.next, "1.12.2 KeepAlive");
  return id.value;
}

export function encode112KeepAlive(id: bigint): Buffer {
  return i64(id);
}

export function encode112Chat(message: string): Buffer {
  return encodeString(message);
}

export function decode112Chat(payload: Buffer): { jsonData: string; position: number; text: string } {
  const jsonData = readString(payload, 0);
  const position = readU8(payload, jsonData.next, "1.12.2 ChatMessage position");
  ensureConsumed(payload, position.next, "1.12.2 ChatMessage");
  let text = jsonData.value;
  try {
    const parsed = JSON.parse(jsonData.value);
    const flat = flattenText(parsed);
    if (flat) text = flat;
  } catch { /* keep raw jsonData if non-JSON text */ }
  return { jsonData: jsonData.value, position: position.value, text };
}

// --- 1.20.1 (Protocol 763) Wire Codecs ---

function skipNamedNbt(buf: Buffer, offset: number, label: string): number {
  const MAX_DEPTH = 512;
  let pos = offset;
  const take = (n: number): void => {
    if (n < 0 || pos + n > buf.length) throw new ProbeError(`truncated ${label} NBT`);
    pos += n;
  };
  const nextU8 = (): number => {
    const r = readU8(buf, pos, `${label} NBT tag`);
    pos = r.next;
    return r.value;
  };
  const nextU16 = (): number => {
    const r = readU16(buf, pos, `${label} NBT len`);
    pos = r.next;
    return r.value;
  };
  const nextI32 = (): number => {
    const r = readI32(buf, pos, `${label} NBT len`);
    pos = r.next;
    return r.value;
  };
  const skipPayload = (tag: number, depth: number): void => {
    if (depth > MAX_DEPTH) throw new ProbeError(`${label} NBT depth exceeded`);
    switch (tag) {
      case 1: take(1); return;
      case 2: take(2); return;
      case 3:
      case 5: take(4); return;
      case 4:
      case 6: take(8); return;
      case 7: take(nextI32()); return;
      case 8: take(nextU16()); return;
      case 9: {
        const elem = nextU8();
        const len = nextI32();
        if (len < 0 || (len > 0 && elem === 0)) throw new ProbeError(`invalid ${label} NBT list`);
        for (let i = 0; i < len; i++) skipPayload(elem, depth + 1);
        return;
      }
      case 10: skipCompound(depth); return;
      case 11: take(nextI32() * 4); return;
      case 12: take(nextI32() * 8); return;
      default: throw new ProbeError(`invalid ${label} NBT tag ${tag}`);
    }
  };
  const skipCompound = (depth: number): void => {
    for (;;) {
      const tag = nextU8();
      if (tag === 0) return;
      take(nextU16());
      skipPayload(tag, depth + 1);
    }
  };
  if (nextU8() !== 10) throw new ProbeError(`invalid ${label} NBT root tag`);
  take(nextU16());
  skipCompound(0);
  return pos;
}

export function encode763Handshake(host: string, port: number, nextState: number, fml3 = false): Buffer {
  return encodeMarkedHandshake(PROTOCOL_1_20_1, FML3_HANDSHAKE_MARKER, host, port, nextState, fml3);
}

export function decode763Handshake(payload: Buffer): {
  protocolVersion: number;
  serverAddress: string;
  cleanHost: string;
  fml3: boolean;
  port: number;
  nextState: number;
} {
  const { marked, ...rest } = decodeMarkedHandshake(FML3_HANDSHAKE_MARKER, "1.20.1 Handshake", payload);
  return { ...rest, fml3: marked };
}

export function encode763LoginStart(username: string, playerUuid?: Buffer): Buffer {
  if (!playerUuid) return Buffer.concat([encodeString(username), Buffer.from([0])]);
  if (playerUuid.length !== 16) throw new ProbeError("1.20.1 LoginStart uuid must be 16 bytes");
  return Buffer.concat([encodeString(username), Buffer.from([1]), playerUuid]);
}

export function decode763LoginStart(payload: Buffer): { username: string; playerUuid: Buffer | null } {
  const username = readString(payload, 0);
  const hasUuid = readBool(payload, username.next, "1.20.1 LoginStart hasUuid");
  let offset = hasUuid.next;
  let playerUuid: Buffer | null = null;
  if (hasUuid.value) {
    if (offset + 16 > payload.length) throw new ProbeError("truncated 1.20.1 LoginStart uuid");
    playerUuid = Buffer.from(payload.subarray(offset, offset + 16));
    offset += 16;
  }
  ensureConsumed(payload, offset, "1.20.1 LoginStart");
  return { username: username.value, playerUuid };
}

export function decode763LoginSuccess(payload: Buffer): { uuid: Buffer; username: string; propertiesCount: number } {
  if (payload.length < 16) throw new ProbeError("truncated 1.20.1 LoginSuccess uuid");
  const uuid = Buffer.from(payload.subarray(0, 16));
  const username = readString(payload, 16);
  if (!username.value) throw new ProbeError("empty username in 1.20.1 LoginSuccess");
  const props = decodeVarInt(payload, username.next);
  if (props.value < 0) throw new ProbeError(`negative properties count in 1.20.1 LoginSuccess: ${props.value}`);
  let offset = props.next;
  for (let i = 0; i < props.value; i++) {
    const pName = readString(payload, offset);
    const pVal = readString(payload, pName.next);
    const isSigned = readBool(payload, pVal.next, "1.20.1 LoginSuccess property isSigned");
    offset = isSigned.next;
    if (isSigned.value) {
      offset = readString(payload, offset).next;
    }
  }
  ensureConsumed(payload, offset, "1.20.1 LoginSuccess");
  return { uuid, username: username.value, propertiesCount: props.value };
}

export type LoginPlay763 = {
  entityId: number;
  isHardcore: boolean;
  gamemode: number;
  previousGamemode: number;
  dimensionNames: string[];
  registryCodecNbt: Buffer;
  dimensionType: string;
  dimensionName: string;
  hashedSeed: bigint;
  maxPlayers: number;
  viewDistance: number;
  simulationDistance: number;
  reducedDebugInfo: boolean;
  enableRespawnScreen: boolean;
  isDebug: boolean;
  isFlat: boolean;
  deathLocation: { dimension: string; pos: BlockPos } | null;
  portalCooldown: number;
};

export function encode763LoginPlay(p: LoginPlay763): Buffer {
  const head = Buffer.alloc(7);
  head.writeInt32BE(p.entityId, 0);
  head.writeUInt8(p.isHardcore ? 1 : 0, 4);
  head.writeUInt8(p.gamemode & 0xff, 5);
  head.writeInt8(p.previousGamemode, 6);
  const parts: Buffer[] = [head, encodeVarInt(p.dimensionNames.length)];
  for (const dim of p.dimensionNames) parts.push(encodeString(dim));
  parts.push(p.registryCodecNbt);
  parts.push(encodeString(p.dimensionType));
  parts.push(encodeString(p.dimensionName));
  parts.push(i64(p.hashedSeed));
  parts.push(encodeVarInt(p.maxPlayers));
  parts.push(encodeVarInt(p.viewDistance));
  parts.push(encodeVarInt(p.simulationDistance));
  parts.push(Buffer.from([
    p.reducedDebugInfo ? 1 : 0,
    p.enableRespawnScreen ? 1 : 0,
    p.isDebug ? 1 : 0,
    p.isFlat ? 1 : 0,
  ]));
  if (p.deathLocation) {
    parts.push(Buffer.from([1]));
    parts.push(encodeString(p.deathLocation.dimension));
    parts.push(i64(packBlockPos1211(p.deathLocation.pos)));
  } else {
    parts.push(Buffer.from([0]));
  }
  parts.push(encodeVarInt(p.portalCooldown));
  return Buffer.concat(parts);
}

export function decode763LoginPlay(payload: Buffer): LoginPlay763 {
  const entityId = readI32(payload, 0, "1.20.1 LoginPlay entityId");
  const isHardcore = readBool(payload, entityId.next, "1.20.1 LoginPlay isHardcore");
  const gamemode = readU8(payload, isHardcore.next, "1.20.1 LoginPlay gamemode");
  const previousGamemode = readI8(payload, gamemode.next, "1.20.1 LoginPlay previousGamemode");
  const dimCount = decodeVarInt(payload, previousGamemode.next);
  if (dimCount.value < 0) throw new ProbeError("negative dimensionNames count in 1.20.1 LoginPlay");
  let offset = dimCount.next;
  const dimensionNames: string[] = [];
  for (let i = 0; i < dimCount.value; i++) {
    const dim = readString(payload, offset);
    dimensionNames.push(dim.value);
    offset = dim.next;
  }
  const nbtEnd = skipNamedNbt(payload, offset, "1.20.1 LoginPlay");
  const registryCodecNbt = Buffer.from(payload.subarray(offset, nbtEnd));
  const dimensionType = readString(payload, nbtEnd);
  const dimensionName = readString(payload, dimensionType.next);
  const hashedSeed = readI64(payload, dimensionName.next, "1.20.1 LoginPlay hashedSeed");
  const maxPlayers = decodeVarInt(payload, hashedSeed.next);
  const viewDistance = decodeVarInt(payload, maxPlayers.next);
  const simulationDistance = decodeVarInt(payload, viewDistance.next);
  const reducedDebugInfo = readBool(payload, simulationDistance.next, "1.20.1 LoginPlay reducedDebugInfo");
  const enableRespawnScreen = readBool(payload, reducedDebugInfo.next, "1.20.1 LoginPlay enableRespawnScreen");
  const isDebug = readBool(payload, enableRespawnScreen.next, "1.20.1 LoginPlay isDebug");
  const isFlat = readBool(payload, isDebug.next, "1.20.1 LoginPlay isFlat");
  const hasDeath = readBool(payload, isFlat.next, "1.20.1 LoginPlay hasDeathLocation");
  offset = hasDeath.next;
  let deathLocation: { dimension: string; pos: BlockPos } | null = null;
  if (hasDeath.value) {
    const deathDim = readString(payload, offset);
    const deathPos = readI64(payload, deathDim.next, "1.20.1 LoginPlay deathPos");
    deathLocation = { dimension: deathDim.value, pos: unpackBlockPos1211(deathPos.value) };
    offset = deathPos.next;
  }
  const portalCooldown = decodeVarInt(payload, offset);
  ensureConsumed(payload, portalCooldown.next, "1.20.1 LoginPlay");
  return {
    entityId: entityId.value,
    isHardcore: isHardcore.value,
    gamemode: gamemode.value,
    previousGamemode: previousGamemode.value,
    dimensionNames,
    registryCodecNbt,
    dimensionType: dimensionType.value,
    dimensionName: dimensionName.value,
    hashedSeed: hashedSeed.value,
    maxPlayers: maxPlayers.value,
    viewDistance: viewDistance.value,
    simulationDistance: simulationDistance.value,
    reducedDebugInfo: reducedDebugInfo.value,
    enableRespawnScreen: enableRespawnScreen.value,
    isDebug: isDebug.value,
    isFlat: isFlat.value,
    deathLocation,
    portalCooldown: portalCooldown.value,
  };
}

export function decode763SpawnPosition(payload: Buffer): { pos: BlockPos; angle: number } {
  const packed = readI64(payload, 0, "1.20.1 SetDefaultSpawnPosition");
  const angle = readFiniteF32(payload, packed.next, "1.20.1 SetDefaultSpawnPosition angle");
  ensureConsumed(payload, angle.next, "1.20.1 SetDefaultSpawnPosition");
  return { pos: unpackBlockPos1211(packed.value), angle: angle.value };
}

export function decode763PlayerPosition(payload: Buffer): PlayerPosLook112 {
  return decodePlayerPosLookFields(payload, "1.20.1 SynchronizePlayerPosition");
}

export function decode763KeepAlive(payload: Buffer): bigint {
  const id = readI64(payload, 0, "1.20.1 KeepAlive");
  ensureConsumed(payload, id.next, "1.20.1 KeepAlive");
  return id.value;
}

export function encode763KeepAlive(id: bigint): Buffer {
  return i64(id);
}

export function encode763ChatCommand(command: string, timestamp = BigInt(Date.now()), salt = 0n): Buffer {
  const clean = command.startsWith("/") ? command.slice(1) : command;
  return Buffer.concat([
    encodeString(clean),
    i64(timestamp),
    i64(salt),
    encodeVarInt(0), // argument_signatures count
    encodeVarInt(0), // message_count (ack offset)
    Buffer.from([0, 0, 0]), // acknowledged FixedBitSet(20)
  ]);
}

export function decode763ChatCommand(payload: Buffer): { command: string; timestamp: bigint; salt: bigint } {
  const cmd = readString(payload, 0);
  const timestamp = readI64(payload, cmd.next, "1.20.1 ChatCommand timestamp");
  const salt = readI64(payload, timestamp.next, "1.20.1 ChatCommand salt");
  const sigCount = decodeVarInt(payload, salt.next);
  if (sigCount.value < 0) throw new ProbeError("negative signature count in 1.20.1 ChatCommand");
  let offset = sigCount.next;
  for (let i = 0; i < sigCount.value; i++) {
    const arg = readString(payload, offset);
    if (arg.next + 256 > payload.length) throw new ProbeError("truncated signature in 1.20.1 ChatCommand");
    offset = arg.next + 256;
  }
  const ackOffset = decodeVarInt(payload, offset);
  if (ackOffset.value < 0) throw new ProbeError("negative ack offset in 1.20.1 ChatCommand");
  if (ackOffset.next + 3 > payload.length) throw new ProbeError("truncated ack bitset in 1.20.1 ChatCommand");
  ensureConsumed(payload, ackOffset.next + 3, "1.20.1 ChatCommand");
  return { command: cmd.value, timestamp: timestamp.value, salt: salt.value };
}

export function decode763SystemChat(payload: Buffer): { jsonContent: string; overlay: boolean; text: string } {
  const jsonContent = readString(payload, 0);
  const overlay = readBool(payload, jsonContent.next, "1.20.1 SystemChat overlay");
  ensureConsumed(payload, overlay.next, "1.20.1 SystemChat");
  let text = jsonContent.value;
  try {
    const parsed = JSON.parse(jsonContent.value);
    const flat = flattenText(parsed);
    if (flat) text = flat;
  } catch { /* keep raw jsonContent if non-JSON text */ }
  return { jsonContent: jsonContent.value, overlay: overlay.value, text };
}

// --- 1.21.1 (Protocol 767) RespawnS2C (0x47) ---

export type Respawn1211 = {
  dimensionType: number;
  dimensionName: string;
  hashedSeed: bigint;
  gamemode: number;
  previousGamemode: number;
  isDebug: boolean;
  isFlat: boolean;
  deathLocation: { dimension: string; pos: BlockPos } | null;
  portalCooldown: number;
  dataKept: number;
};

export function encode1211Respawn(r: Respawn1211): Buffer {
  const parts: Buffer[] = [
    encodeVarInt(r.dimensionType),
    encodeString(r.dimensionName),
    i64(r.hashedSeed),
    Buffer.from([r.gamemode & 0xff, r.previousGamemode & 0xff, r.isDebug ? 1 : 0, r.isFlat ? 1 : 0]),
  ];
  if (r.deathLocation) {
    parts.push(Buffer.from([1]));
    parts.push(encodeString(r.deathLocation.dimension));
    parts.push(i64(packBlockPos1211(r.deathLocation.pos)));
  } else {
    parts.push(Buffer.from([0]));
  }
  parts.push(encodeVarInt(r.portalCooldown));
  parts.push(Buffer.from([r.dataKept & 0xff]));
  return Buffer.concat(parts);
}

export function decode1211Respawn(payload: Buffer): Respawn1211 {
  const dimensionType = decodeVarInt(payload, 0);
  const dimensionName = readString(payload, dimensionType.next);
  const hashedSeed = readI64(payload, dimensionName.next, "1.21.1 Respawn hashedSeed");
  const gamemode = readU8(payload, hashedSeed.next, "1.21.1 Respawn gamemode");
  const previousGamemode = readI8(payload, gamemode.next, "1.21.1 Respawn previousGamemode");
  const isDebug = readBool(payload, previousGamemode.next, "1.21.1 Respawn isDebug");
  const isFlat = readBool(payload, isDebug.next, "1.21.1 Respawn isFlat");
  const hasDeath = readBool(payload, isFlat.next, "1.21.1 Respawn hasDeathLocation");
  let offset = hasDeath.next;
  let deathLocation: { dimension: string; pos: BlockPos } | null = null;
  if (hasDeath.value) {
    const deathDim = readString(payload, offset);
    const deathPos = readI64(payload, deathDim.next, "1.21.1 Respawn deathPos");
    deathLocation = { dimension: deathDim.value, pos: unpackBlockPos1211(deathPos.value) };
    offset = deathPos.next;
  }
  const portalCooldown = decodeVarInt(payload, offset);
  const dataKept = readU8(payload, portalCooldown.next, "1.21.1 Respawn dataKept");
  ensureConsumed(payload, dataKept.next, "1.21.1 Respawn");
  return {
    dimensionType: dimensionType.value,
    dimensionName: dimensionName.value,
    hashedSeed: hashedSeed.value,
    gamemode: gamemode.value,
    previousGamemode: previousGamemode.value,
    isDebug: isDebug.value,
    isFlat: isFlat.value,
    deathLocation,
    portalCooldown: portalCooldown.value,
    dataKept: dataKept.value,
  };
}

export function matchesDimensionTarget(target: string, actualDimensionName: string): boolean {
  const req = target.trim().toLowerCase();
  const actual = actualDimensionName.trim().toLowerCase();
  if (!req || !actual) return false;
  if (req === actual) return true;
  const actualShort = actual.includes(":") ? actual.slice(actual.indexOf(":") + 1) : actual;
  if (req === actualShort) return true;
  if (req === "nether" && actualShort === "the_nether") return true;
  if (req === "end" && actualShort === "the_end") return true;
  return false;
}
