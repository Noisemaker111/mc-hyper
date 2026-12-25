// Headless multi-protocol (767 = 1.21.1, 763 = 1.20.1 + FML3, 340 = 1.12.2 + FML) TCP wire probe.
import { connect, type Socket } from "node:net";
export * from "./client-probe-wire.ts";
import {
  PROTOCOL_1_21_1,
  PROTOCOL_1_20_1,
  PROTOCOL_1_12_2,
  ArgError,
  ProbeError,
  encodeVarInt,
  decodeVarInt,
  encodeString,
  readString,
  FrameCodec,
  flattenText,
  extractSystemChatText,
  encode112Handshake,
  encode112LoginStart,
  decode112LoginSuccess,
  decode112JoinGame,
  decode112SpawnPosition,
  decode112PlayerPosLook,
  decode112KeepAlive,
  encode112KeepAlive,
  encode112Chat,
  decode112Chat,
  encode763Handshake,
  encode763LoginStart,
  decode763LoginSuccess,
  decode763LoginPlay,
  decode763SpawnPosition,
  decode763PlayerPosition,
  decode763KeepAlive,
  encode763KeepAlive,
  encode763ChatCommand,
  decode763SystemChat,
  decode1211Respawn,
  ensureConsumed,
  i64,
  matchesDimensionTarget,
  type SupportedProtocol,
  type Packet,
} from "./client-probe-wire.ts";
export type ProbeLoader = "vanilla" | "neoforge" | "fabric";

export const LOADER_REGISTER_CHANNELS: Record<Exclude<ProbeLoader, "vanilla">, readonly string[]> = {
  neoforge: ["neoforge:register", "neoforge:frozen_registry_sync"],
  fabric: ["fabric:registry/sync", "fabric:registry/sync/direct"],
};

export type ProbeOpts = {
  host: string;
  port: number;
  mode: "status" | "play";
  protocol?: SupportedProtocol;
  fml?: boolean;
  fml3?: boolean;
  loader?: ProbeLoader;
  timeoutMs: number;
  clients?: number;
  expectRegistries?: number;
  expectChunks?: number;
  cmd?: string;
  cmds?: string[];
  testMove?: boolean;
  testChest?: boolean;
  testDim?: string;
  /** The player to join as, instead of `ProbeBot`. */
  name?: string;
  /** A test's own part in play: it sees every packet and may answer; the probe ends once it is `done`. */
  script?: { on(id: number, payload: Buffer, send: (id: number, payload: Buffer) => void): void; done(): boolean };
};

export type ProbeResult = {
  status: "OK";
  protocol: number;
  mode?: "status" | "play";
  fml?: boolean;
  fmlMods?: number;
  fml3?: boolean;
  fml3Mods?: number;
  loader?: ProbeLoader;
  clients?: number;
  motd: string;
  max: number;
  registries: number;
  chunks: number;
  customPayloads?: number;
  channelsAcked?: number;
  recipesPackets?: number;
  screenPackets?: number;
  slotPackets?: number;
  elapsedMs: number;
  chat?: string;
  /** Every system chat message seen in play, command replies or not. */
  systemChat?: string[];
  terrainReady?: boolean;
  keepaliveAcked?: boolean;
  cmdReply?: string;
  moveOk?: boolean;
  chestOk?: boolean;
  dimOk?: boolean;
  dimName?: string;
};

function normalizeCmd(raw: string): string {
  const cmd = raw.startsWith("/") ? raw.slice(1) : raw;
  if (!cmd.trim()) throw new ArgError("--cmd must be a non-empty command");
  return cmd;
}

function resolveCmds(opts: ProbeOpts): string[] {
  if (opts.cmds && opts.cmds.length) return opts.cmds.map(normalizeCmd);
  if (opts.cmd !== undefined) return [normalizeCmd(opts.cmd)];
  return ["tps"];
}

function validateOpts(opts: ProbeOpts): {
  clients: number;
  cmds: string[];
  loader: ProbeLoader;
  protocol: SupportedProtocol;
  fml: boolean;
  fml3: boolean;
} {
  const clients = opts.clients ?? 1;
  if (!Number.isSafeInteger(clients) || clients < 1) throw new ArgError("--clients must be a positive integer");
  const protocol = opts.protocol ?? PROTOCOL_1_21_1;
  if (protocol !== PROTOCOL_1_21_1 && protocol !== PROTOCOL_1_20_1 && protocol !== PROTOCOL_1_12_2) {
    throw new ArgError("--protocol must be 767|763|340");
  }
  const loader: ProbeLoader = opts.loader ?? "vanilla";
  if (loader !== "vanilla" && loader !== "neoforge" && loader !== "fabric") {
    throw new ArgError("--loader must be vanilla|neoforge|fabric");
  }
  if (opts.testDim !== undefined) {
    if (!opts.testDim.trim()) throw new ArgError("--test-dim must be a non-empty dimension name");
    if (protocol !== PROTOCOL_1_21_1) throw new ArgError("--test-dim is only supported with --protocol 767");
  }
  for (const [flag, v] of [["--expect-registries", opts.expectRegistries], ["--expect-chunks", opts.expectChunks]] as const) {
    if (v !== undefined && (!Number.isSafeInteger(v) || v < 0)) throw new ArgError(`${flag} must be a non-negative integer`);
  }
  return { clients, cmds: resolveCmds(opts), loader, protocol, fml: Boolean(opts.fml), fml3: Boolean(opts.fml3) };
}

export type ParsedProbeOpts = ProbeOpts & {
  help: boolean;
  protocol: SupportedProtocol;
  fml: boolean;
  fml3: boolean;
  clients: number;
  loader: ProbeLoader;
  testMove: boolean;
  testChest: boolean;
};

export function parseArgs(argv: string[]): ParsedProbeOpts {
  const cmdInput: string[] = [];
  const opts: ParsedProbeOpts = {
    host: "127.0.0.1",
    port: 0,
    mode: "status",
    protocol: PROTOCOL_1_21_1,
    fml: false,
    fml3: false,
    loader: "vanilla",
    timeoutMs: 5000,
    clients: 1,
    help: false,
    testMove: false,
    testChest: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const need = (flag: string): string => {
      const v = argv[++i];
      if (v === undefined) throw new ArgError(`${flag} requires a value`);
      return v;
    };
    if (a === "--help" || a === "-h") opts.help = true;
    else if (a === "--host") opts.host = need(a);
    else if (a === "--port") {
      opts.port = Number(need(a));
      if (!Number.isInteger(opts.port) || opts.port < 1 || opts.port > 65535) throw new ArgError("--port must be 1..65535");
    } else if (a === "--mode") {
      const v = need(a);
      if (v !== "status" && v !== "play") throw new ArgError("--mode must be status|play");
      opts.mode = v;
    } else if (a === "--protocol") {
      const raw = need(a);
      const p = Number(raw);
      if (!/^\d+$/.test(raw) || (p !== PROTOCOL_1_21_1 && p !== PROTOCOL_1_20_1 && p !== PROTOCOL_1_12_2)) {
        throw new ArgError("--protocol must be 767|763|340");
      }
      opts.protocol = p;
    } else if (a === "--fml") {
      opts.fml = true;
    } else if (a === "--fml3") {
      opts.fml3 = true;
    } else if (a === "--loader") {
      const v = need(a);
      if (v !== "vanilla" && v !== "neoforge" && v !== "fabric") throw new ArgError("--loader must be vanilla|neoforge|fabric");
      opts.loader = v;
    } else if (a === "--timeout-ms") {
      opts.timeoutMs = Number(need(a));
      if (!Number.isInteger(opts.timeoutMs) || opts.timeoutMs < 1) throw new ArgError("--timeout-ms must be a positive integer");
    } else if (a === "--clients") {
      const raw = need(a);
      opts.clients = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.clients) || opts.clients < 1) throw new ArgError("--clients must be a positive integer");
    } else if (a === "--expect-registries") {
      const raw = need(a);
      opts.expectRegistries = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.expectRegistries) || opts.expectRegistries < 0) throw new ArgError("--expect-registries must be a non-negative integer");
    } else if (a === "--expect-chunks") {
      const raw = need(a);
      opts.expectChunks = Number(raw);
      if (!/^\d+$/.test(raw) || !Number.isSafeInteger(opts.expectChunks) || opts.expectChunks < 0) throw new ArgError("--expect-chunks must be a non-negative integer");
    } else if (a === "--cmd") {
      cmdInput.push(normalizeCmd(need(a)));
    } else if (a === "--test-move") {
      opts.testMove = true;
    } else if (a === "--test-chest") {
      opts.testChest = true;
    } else if (a === "--test-dim") {
      const raw = need(a).trim();
      if (!raw) throw new ArgError("--test-dim must be a non-empty dimension name");
      opts.testDim = raw;
    } else throw new ArgError(`unknown flag ${a}`);
  }
  if (cmdInput.length) {
    opts.cmds = cmdInput;
    opts.cmd = cmdInput[0];
  } else {
    opts.cmds = ["tps"];
    opts.cmd = "tps";
  }
  if (!opts.help) {
    if (opts.port === 0) throw new ArgError("--port is required");
    validateOpts(opts);
  }
  return opts;
}

export const USAGE =
  "Usage: bun tools/client-probe.ts --host 127.0.0.1 --port <p> [--mode status|play] [--protocol 767|763|340] [--fml] [--fml3] [--loader vanilla|neoforge|fabric] [--timeout-ms 5000] [--clients <n>] [--expect-registries <n>] [--expect-chunks <n>] [--cmd <command>] [--test-move] [--test-chest] [--test-dim <name>] [--help]";

class Conn {
  private codec = new FrameCodec();
  private buf: Buffer = Buffer.alloc(0);
  private wake: (() => void) | null = null;
  private dead: Error | null = null;
  constructor(private socket: Socket, private deadline: number) {
    socket.on("data", (chunk: Buffer) => {
      this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
      this.wake?.();
    });
    socket.on("error", (e) => this.fail(e));
    socket.on("close", () => this.fail(new ProbeError("connection closed")));
  }
  private fail(e: Error) {
    if (this.dead) return;
    this.dead = e;
    this.wake?.();
  }
  setThreshold(t: number | null) { this.codec.threshold = t; }
  sendRaw(data: Buffer) { this.socket.write(data); }
  send(id: number, payload: Buffer = Buffer.alloc(0)) { this.socket.write(this.codec.encodePacket(id, payload)); }
  async next(): Promise<Packet> {
    // Parse one frame per call so a SetCompression packet coalesced in the
    // same TCP chunk takes effect before the following frame is decoded.
    for (;;) {
      if (this.dead) throw this.dead;
      let decoded: { packet: Packet; rest: Buffer } | null;
      try {
        decoded = this.codec.decodeOne(this.buf);
      } catch (e) {
        this.fail(e instanceof Error ? e : new ProbeError(String(e)));
        throw this.dead;
      }
      if (decoded) {
        this.buf = decoded.rest;
        return decoded.packet;
      }
      const ms = this.deadline - Date.now();
      if (ms <= 0) throw new ProbeError("timeout");
      await new Promise<void>((resolve) => {
        const timer = setTimeout(() => { this.wake = null; resolve(); }, ms);
        this.wake = () => { clearTimeout(timer); this.wake = null; resolve(); };
      });
    }
  }
}

function connectTcp(host: string, port: number, timeoutMs: number): Promise<Socket> {
  return new Promise((resolve, reject) => {
    const socket = connect({ host, port });
    const timer = setTimeout(() => { socket.destroy(); reject(new ProbeError("connect timeout")); }, timeoutMs);
    socket.once("connect", () => { clearTimeout(timer); resolve(socket); });
    socket.once("error", (e) => { clearTimeout(timer); reject(e); });
  });
}

async function runStatusProbe(
  conn: Conn,
  opts: ProbeOpts,
  protocol: SupportedProtocol,
  fml: boolean,
  fml3: boolean,
  loader: ProbeLoader,
  clientsTotal: number,
  started: number,
): Promise<ProbeResult> {
  const hsPayload =
    protocol === PROTOCOL_1_12_2
      ? encode112Handshake(opts.host, opts.port, 1, fml)
      : protocol === PROTOCOL_1_20_1
        ? encode763Handshake(opts.host, opts.port, 1, fml3)
        : (() => {
            const portBuf = Buffer.alloc(2);
            portBuf.writeUInt16BE(opts.port, 0);
            return Buffer.concat([encodeVarInt(PROTOCOL_1_21_1), encodeString(opts.host), portBuf, encodeVarInt(1)]);
          })();
  conn.send(0x00, hsPayload);
  conn.send(0x00);
  const resp = await conn.next();
  if (resp.id !== 0) throw new ProbeError(`expected status response 0x00, got 0x${resp.id.toString(16)}`);
  const jsonStr = readString(resp.payload, 0).value;
  let parsed: {
    description?: unknown;
    players?: { max?: number };
    version?: { protocol?: unknown };
    modinfo?: { type?: unknown; modList?: unknown };
    forgeData?: { mods?: unknown };
  };
  try { parsed = JSON.parse(jsonStr); } catch { throw new ProbeError("status JSON parse failed"); }
  if (protocol === PROTOCOL_1_12_2 && parsed.version?.protocol !== PROTOCOL_1_12_2) {
    throw new ProbeError(`expected status version.protocol=340, got ${String(parsed.version?.protocol)}`);
  }
  if (protocol === PROTOCOL_1_20_1 && parsed.version?.protocol !== PROTOCOL_1_20_1) {
    throw new ProbeError(`expected status version.protocol=763, got ${String(parsed.version?.protocol)}`);
  }
  const motd = flattenText(parsed.description ?? "").replace(/\s+/g, " ").trim().slice(0, 80);
  const max = typeof parsed.players?.max === "number" ? parsed.players.max : 0;
  const fmlMods = Array.isArray(parsed.modinfo?.modList) ? parsed.modinfo.modList.length : 0;
  const fml3Mods = Array.isArray(parsed.forgeData?.mods) ? parsed.forgeData.mods.length : 0;
  const pingVal = 0x0102030405060708n;
  conn.send(1, i64(pingVal));
  const pong = await conn.next();
  if (pong.id !== 1 || pong.payload.length !== 8 || pong.payload.readBigInt64BE(0) !== pingVal) {
    throw new ProbeError("ping/pong mismatch");
  }
  return {
    status: "OK",
    protocol,
    mode: "status",
    ...(protocol === PROTOCOL_1_12_2 ? { fml, fmlMods } : {}),
    ...(protocol === PROTOCOL_1_20_1 ? { fml3, fml3Mods } : {}),
    loader,
    clients: clientsTotal,
    motd,
    max,
    registries: 0,
    chunks: 0,
    customPayloads: 0,
    channelsAcked: 0,
    elapsedMs: Date.now() - started,
    terrainReady: false,
    keepaliveAcked: false,
    cmdReply: "SKIP",
    ...(opts.testMove ? { moveOk: false } : {}),
    ...(opts.testChest ? { chestOk: false } : {}),
    ...(opts.testDim ? { dimOk: false } : {}),
  };
}

async function runPlay112(
  conn: Conn,
  opts: ProbeOpts,
  clientIndex: number,
  clientsTotal: number,
  cmds: string[],
  loader: ProbeLoader,
  fml: boolean,
  started: number,
): Promise<ProbeResult> {
  conn.send(0x00, encode112Handshake(opts.host, opts.port, 2, fml));
  const name = clientIndex === 0 ? "ProbeBot" : `ProbeBot${clientIndex + 1}`;
  conn.send(0x00, encode112LoginStart(name));
  let loginDone = false;
  while (!loginDone) {
    const p = await conn.next();
    if (p.id === 0x03) {
      const thresh = decodeVarInt(p.payload, 0);
      ensureConsumed(p.payload, thresh.next, "1.12.2 SetCompression");
      conn.setThreshold(thresh.value < 0 ? null : thresh.value);
    } else if (p.id === 0x02) {
      decode112LoginSuccess(p.payload);
      loginDone = true;
    } else if (p.id === 0x00) {
      throw new ProbeError(`login disconnect: ${extractSystemChatText(p.payload)}`);
    } else {
      throw new ProbeError(`unexpected login packet 0x${p.id.toString(16)}`);
    }
  }

  let joinGameSeen = false;
  let spawnPosSeen = false;
  let posLookSeen = false;
  let keepaliveAcked = false;
  let chunks = 0;
  let customPayloads = 0;
  let chat = "";
  const cmdReplies: string[] = [];
  let awaitingCmd = false;

  const advance = () => {
    if (joinGameSeen && spawnPosSeen && posLookSeen && keepaliveAcked && !awaitingCmd && cmdReplies.length < cmds.length) {
      conn.send(0x02, encode112Chat(`/${cmds[cmdReplies.length]}`));
      awaitingCmd = true;
    }
  };

  for (;;) {
    const p = await conn.next();
    if (p.id === 0x23) {
      decode112JoinGame(p.payload);
      joinGameSeen = true;
    } else if (p.id === 0x46) {
      decode112SpawnPosition(p.payload);
      spawnPosSeen = true;
    } else if (p.id === 0x2f) {
      const posLook = decode112PlayerPosLook(p.payload);
      conn.send(0x00, encodeVarInt(posLook.teleportId));
      posLookSeen = true;
    } else if (p.id === 0x1f) {
      const kaId = decode112KeepAlive(p.payload);
      conn.send(0x0b, encode112KeepAlive(kaId));
      keepaliveAcked = true;
    } else if (p.id === 0x20) {
      chunks++;
    } else if (p.id === 0x18) {
      customPayloads++;
    } else if (p.id === 0x0f) {
      const msg = decode112Chat(p.payload);
      if (awaitingCmd) {
        if (!msg.text.trim()) throw new ProbeError(`empty chat reply for command ${cmds[cmdReplies.length]}`);
        chat = msg.text;
        cmdReplies.push(msg.text);
        awaitingCmd = false;
      }
    } else if (p.id === 0x1a) {
      throw new ProbeError(`play disconnect: ${extractSystemChatText(p.payload)}`);
    }
    advance();
    if (joinGameSeen && spawnPosSeen && posLookSeen && keepaliveAcked && cmdReplies.length >= cmds.length) {
      if (opts.expectChunks !== undefined && chunks < opts.expectChunks) {
        throw new ProbeError(`chunks ${chunks} < expected ${opts.expectChunks}`);
      }
      return {
        status: "OK",
        protocol: PROTOCOL_1_12_2,
        mode: "play",
        fml,
        fmlMods: 0,
        loader,
        clients: clientsTotal,
        motd: "",
        max: 0,
        registries: 0,
        chunks,
        customPayloads,
        channelsAcked: 0,
        elapsedMs: Date.now() - started,
        chat,
        terrainReady: true,
        keepaliveAcked,
        cmdReply: "OK",
      };
    }
  }
}

async function runPlay763(
  conn: Conn,
  opts: ProbeOpts,
  clientIndex: number,
  clientsTotal: number,
  cmds: string[],
  loader: ProbeLoader,
  fml3: boolean,
  started: number,
): Promise<ProbeResult> {
  conn.send(0x00, encode763Handshake(opts.host, opts.port, 2, fml3));
  const name = clientIndex === 0 ? "ProbeBot" : `ProbeBot${clientIndex + 1}`;
  conn.send(0x00, encode763LoginStart(name));
  let loginDone = false;
  while (!loginDone) {
    const p = await conn.next();
    if (p.id === 0x03) {
      const thresh = decodeVarInt(p.payload, 0);
      ensureConsumed(p.payload, thresh.next, "1.20.1 SetCompression");
      conn.setThreshold(thresh.value < 0 ? null : thresh.value);
    } else if (p.id === 0x02) {
      decode763LoginSuccess(p.payload);
      loginDone = true;
    } else if (p.id === 0x00) {
      throw new ProbeError(`login disconnect: ${extractSystemChatText(p.payload)}`);
    } else {
      throw new ProbeError(`unexpected login packet 0x${p.id.toString(16)}`);
    }
  }

  let loginPlaySeen = false;
  let spawnPosSeen = false;
  let posSyncSeen = false;
  let keepaliveAcked = false;
  let chunks = 0;
  let customPayloads = 0;
  let chat = "";
  const cmdReplies: string[] = [];
  let awaitingCmd = false;

  const advance = () => {
    if (loginPlaySeen && spawnPosSeen && posSyncSeen && keepaliveAcked && !awaitingCmd && cmdReplies.length < cmds.length) {
      conn.send(0x04, encode763ChatCommand(cmds[cmdReplies.length]));
      awaitingCmd = true;
    }
  };

  for (;;) {
    const p = await conn.next();
    if (p.id === 0x28) {
      decode763LoginPlay(p.payload);
      loginPlaySeen = true;
    } else if (p.id === 0x50) {
      decode763SpawnPosition(p.payload);
      spawnPosSeen = true;
    } else if (p.id === 0x3c) {
      const pos = decode763PlayerPosition(p.payload);
      conn.send(0x00, encodeVarInt(pos.teleportId));
      posSyncSeen = true;
    } else if (p.id === 0x23) {
      const kaId = decode763KeepAlive(p.payload);
      conn.send(0x12, encode763KeepAlive(kaId));
      keepaliveAcked = true;
    } else if (p.id === 0x24) {
      chunks++;
    } else if (p.id === 0x17) {
      customPayloads++;
    } else if (p.id === 0x64) {
      const msg = decode763SystemChat(p.payload);
      if (awaitingCmd) {
        if (!msg.text.trim()) throw new ProbeError(`empty chat reply for command ${cmds[cmdReplies.length]}`);
        chat = msg.text;
        cmdReplies.push(msg.text);
        awaitingCmd = false;
      }
    } else if (p.id === 0x1a) {
      throw new ProbeError(`play disconnect: ${extractSystemChatText(p.payload)}`);
    }
    advance();
    if (loginPlaySeen && spawnPosSeen && posSyncSeen && keepaliveAcked && cmdReplies.length >= cmds.length) {
      if (opts.expectChunks !== undefined && chunks < opts.expectChunks) {
        throw new ProbeError(`chunks ${chunks} < expected ${opts.expectChunks}`);
      }
      return {
        status: "OK",
        protocol: PROTOCOL_1_20_1,
        mode: "play",
        fml3,
        fml3Mods: 0,
        loader,
        clients: clientsTotal,
        motd: "",
        max: 0,
        registries: 0,
        chunks,
        customPayloads,
        channelsAcked: 0,
        elapsedMs: Date.now() - started,
        chat,
        terrainReady: true,
        keepaliveAcked,
        cmdReply: "OK",
      };
    }
  }
}

async function runOneProbe(
  opts: ProbeOpts,
  clientIndex: number,
  clientsTotal: number,
  cmds: string[],
  loader: ProbeLoader,
  protocol: SupportedProtocol,
  fml: boolean,
  fml3: boolean,
): Promise<ProbeResult> {
  const started = Date.now();
  const deadline = started + opts.timeoutMs;
  const socket = await connectTcp(opts.host, opts.port, opts.timeoutMs);
  const conn = new Conn(socket, deadline);
  try {
    if (opts.mode === "status") {
      return await runStatusProbe(conn, opts, protocol, fml, fml3, loader, clientsTotal, started);
    }
    if (protocol === PROTOCOL_1_12_2) {
      return await runPlay112(conn, opts, clientIndex, clientsTotal, cmds, loader, fml, started);
    }
    if (protocol === PROTOCOL_1_20_1) {
      return await runPlay763(conn, opts, clientIndex, clientsTotal, cmds, loader, fml3, started);
    }

    const base = { status: "OK" as const, protocol: PROTOCOL_1_21_1, mode: opts.mode, loader, clients: clientsTotal };
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(opts.port, 0);
    const hsBody = Buffer.concat([encodeVarInt(PROTOCOL_1_21_1), encodeString(opts.host), portBuf, encodeVarInt(2)]);
    conn.send(0x00, hsBody);
    const name = opts.name ?? (clientIndex === 0 ? "ProbeBot" : `ProbeBot${clientIndex + 1}`);
    const uuid = Buffer.alloc(16, 0);
    uuid[6] = 0x40;
    uuid[8] = 0x80;
    uuid[15] = clientIndex;
    conn.send(0, Buffer.concat([encodeString(name), uuid]));
    let loginDone = false;
    while (!loginDone) {
      const p = await conn.next();
      if (p.id === 3) {
        const thresh = decodeVarInt(p.payload, 0).value;
        conn.setThreshold(thresh < 0 ? null : thresh);
      } else if (p.id === 2) loginDone = true;
      else if (p.id === 0) throw new ProbeError(`login disconnect: ${extractSystemChatText(p.payload)}`);
      else throw new ProbeError(`unexpected login packet 0x${p.id.toString(16)}`);
    }
    conn.send(3);
    let registries = 0;
    let chunks = 0;
    let customPayloads = 0;
    let channelsAcked = 0;
    let finishConfigSeen = false;
    let recipesPackets = 0;
    let screenPackets = 0;
    let slotPackets = 0;
    let playLogin = false;
    let teleportId: number | null = null;
    let teleportConfirmed = false;
    let terrainReady = false;
    let chunkBatchFinished = false;
    let keepaliveAcked = false;
    let sentPlay = false;
    let chat = "";
    const systemChat: string[] = [];
    const cmdReplies: string[] = [];
    let awaitingCmd = false;
    let spawnX = 0;
    let spawnY = 64;
    let spawnZ = 0;
    let spawnYaw = 0;
    let spawnPitch = 0;
    let moveSent = !opts.testMove;
    let moveOk = !opts.testMove;
    let chestSent = !opts.testChest;
    let chestWindowId: number | null = null;
    let chestOk = !opts.testChest;
    let dimSent = !opts.testDim;
    let dimRespawnSeen = !opts.testDim;
    let dimCenterChunkSeen = !opts.testDim;
    let dimPosSyncSeen = !opts.testDim;
    let dimChatSeen = !opts.testDim;
    let dimOk = !opts.testDim;
    let dimName: string | undefined;
    const sendMoveAndSwing = () => {
      const posRot = Buffer.alloc(33);
      const view = new DataView(posRot.buffer, posRot.byteOffset, 33);
      view.setFloat64(0, spawnX + 1.0, false);
      view.setFloat64(8, spawnY, false);
      view.setFloat64(16, spawnZ, false);
      view.setFloat32(24, spawnYaw + 15.0, false);
      view.setFloat32(28, spawnPitch, false);
      posRot[32] = 1;
      conn.send(0x1b, posRot);
      conn.send(0x36, encodeVarInt(0));
      moveSent = true;
      moveOk = true;
    };
    const advancePlay = () => {
      const joinReady = playLogin && terrainReady && chunkBatchFinished && keepaliveAcked && teleportConfirmed;
      if (opts.testMove && !moveSent) {
        if (!joinReady) return;
        sendMoveAndSwing();
      }
      if (opts.testChest && !chestSent) {
        if (!joinReady || !moveSent) return;
        conn.send(0x04, encodeString("chest"));
        chestSent = true;
      }
      if (opts.testDim && !dimSent) {
        if (!joinReady || !moveSent || !chestOk) return;
        conn.send(0x04, encodeString(`dim ${opts.testDim}`));
        dimSent = true;
      }
      if (teleportConfirmed && moveSent && chestOk && dimOk && !awaitingCmd && cmdReplies.length < cmds.length) {
        conn.send(0x04, encodeString(cmds[cmdReplies.length]));
        awaitingCmd = true;
      }
    };
    const maybeFinishConfig = () => {
      if (!finishConfigSeen) return;
      if (loader !== "vanilla" && channelsAcked < 1) return;
      conn.send(3);
      sentPlay = true;
    };
    const checkExpectations = () => {
      if (opts.expectRegistries !== undefined && registries < opts.expectRegistries) throw new ProbeError(`registries ${registries} < expected ${opts.expectRegistries}`);
      if (opts.expectChunks !== undefined && chunks < opts.expectChunks) throw new ProbeError(`chunks ${chunks} < expected ${opts.expectChunks}`);
      if (loader !== "vanilla" && channelsAcked < 1) throw new ProbeError(`channelsAcked ${channelsAcked} < expected 1`);
    };
    for (;;) {
      const p = await conn.next();
      if (!sentPlay) {
        if (p.id === 0x0e) {
          conn.send(0x07, encodeVarInt(0)); // SelectKnownPacksC2S
          if (loader !== "vanilla") {
            const channels = LOADER_REGISTER_CHANNELS[loader].join("\0");
            conn.send(0x02, Buffer.concat([encodeString("minecraft:register"), Buffer.from(channels, "utf8")]));
          }
          continue;
        }
        if (p.id === 0x01) {
          const ch = readString(p.payload, 0);
          if (!ch.value) throw new ProbeError("empty custom payload channel");
          const body = p.payload.subarray(ch.next);
          customPayloads++;
          if (ch.value === "minecraft:register" || ch.value === "neoforge:register" || ch.value === "REGISTER") {
            const raw = body.toString("utf8").replace(/\0$/, "");
            const list = raw ? raw.split("\0").filter((s) => s.length > 0) : [];
            channelsAcked += Math.max(1, list.length);
          } else {
            channelsAcked += 1;
          }
          maybeFinishConfig();
          continue;
        }
        if (p.id === 0x07) { registries++; continue; }
        if (p.id === 0x0c || p.id === 0x0d) continue; // enabled features, tags
        if (p.id === 0x04) { conn.send(0x04, p.payload.subarray(0, 8)); continue; }
        if (p.id === 0x05) { conn.send(0x05, p.payload.subarray(0, 8)); continue; }
        if (p.id !== 0x03) throw new ProbeError(`unexpected configuration packet 0x${p.id.toString(16)}`);
        finishConfigSeen = true;
        maybeFinishConfig();
        continue;
      }
      // Play phase: strict 1.21.1 desktop join sequence.
      if (p.id === 0x2b) playLogin = true;
      else if (p.id === 0x22) {
        if (p.payload.length < 1) throw new ProbeError("truncated game event packet");
        if (p.payload[0] === 13) {
          if (p.payload.length < 5) throw new ProbeError("truncated game event packet");
          terrainReady = true;
        }
      } else if (p.id === 0x0d) {
        // ChunkBatchStartS2C: batch delimiters only; reply on Finished.
      } else if (p.id === 0x0c) {
        const batchSize = decodeVarInt(p.payload, 0).value;
        if (batchSize < 0) throw new ProbeError(`bad chunk batch size ${batchSize}`);
        chunkBatchFinished = true;
        const perTick = Buffer.alloc(4);
        perTick.writeFloatBE(20.0, 0);
        conn.send(0x08, perTick);
      } else if (p.id === 0x27) chunks++;
      else if (p.id === 0x77) recipesPackets++;
      else if (p.id === 0x33) {
        screenPackets++;
        if (chestSent && !chestOk && chestWindowId === null) {
          const wid = decodeVarInt(p.payload, 0);
          const wtype = decodeVarInt(p.payload, wid.next);
          if (wid.value < 0 || wtype.value < 0) throw new ProbeError("invalid open screen packet");
          chestWindowId = wid.value;
        }
      } else if (p.id === 0x15) {
        slotPackets++;
        if (chestSent && !chestOk && chestWindowId !== null) {
          if (p.payload.length < 1) throw new ProbeError("truncated container set slot packet");
          if (p.payload.readInt8(0) === chestWindowId) {
            conn.send(0x0f, Buffer.from([chestWindowId & 0xff]));
            chestOk = true;
          }
        }
      } else if (p.id === 0x26) {
        if (p.payload.length < 8) throw new ProbeError("truncated play keep-alive packet");
        conn.send(0x18, p.payload.subarray(0, 8));
        keepaliveAcked = true;
      } else if (p.id === 0x47) {
        if (opts.testDim && dimSent && !dimRespawnSeen) {
          const respawn = decode1211Respawn(p.payload);
          if (!matchesDimensionTarget(opts.testDim, respawn.dimensionName)) {
            throw new ProbeError(`respawn dimension mismatch: expected ${opts.testDim}, got ${respawn.dimensionName}`);
          }
          dimRespawnSeen = true;
          dimName = respawn.dimensionName;
        }
      } else if (p.id === 0x54) {
        if (p.payload.length < 2) throw new ProbeError("truncated SetCenterChunk packet");
        if (opts.testDim && dimSent && dimRespawnSeen) {
          dimCenterChunkSeen = true;
        }
      } else if (p.id === 0x40) {
        if (p.payload.length < 33) throw new ProbeError("truncated player position packet");
        const view = new DataView(p.payload.buffer, p.payload.byteOffset, 33);
        spawnX = view.getFloat64(0, false);
        spawnY = view.getFloat64(8, false);
        spawnZ = view.getFloat64(16, false);
        spawnYaw = view.getFloat32(24, false);
        spawnPitch = view.getFloat32(28, false);
        teleportId = decodeVarInt(p.payload, 33).value;
        conn.send(0x00, encodeVarInt(teleportId));
        teleportConfirmed = true;
        if (opts.testDim && dimSent && dimRespawnSeen) {
          dimPosSyncSeen = true;
        }
      } else if (p.id === 0x6c) {
        systemChat.push(extractSystemChatText(p.payload));
        if (opts.testDim && dimSent && !dimChatSeen && !awaitingCmd) {
          const text = extractSystemChatText(p.payload);
          if (!text.trim()) throw new ProbeError(`empty system chat reply for /dim ${opts.testDim}`);
          dimChatSeen = true;
        } else if (awaitingCmd) {
          const text = extractSystemChatText(p.payload);
          if (!text.trim()) throw new ProbeError(`empty system chat reply for command ${cmds[cmdReplies.length]}`);
          chat = text;
          cmdReplies.push(text);
          awaitingCmd = false;
        }
        // Unsolicited system chat is not a command reply; ignore it.
      } else if (p.id === 0x1d) {
        throw new ProbeError(`play disconnect: ${extractSystemChatText(p.payload)}`);
      }
      if (opts.testDim && dimSent && dimRespawnSeen && dimCenterChunkSeen && dimPosSyncSeen && dimChatSeen) {
        dimOk = true;
      }
      opts.script?.on(p.id, p.payload, (id, payload) => conn.send(id, payload));
      advancePlay();
      if ((opts.script?.done() ?? true) && playLogin && terrainReady && chunkBatchFinished && keepaliveAcked && teleportConfirmed && moveOk && chestOk && dimOk && cmdReplies.length >= cmds.length) {
        checkExpectations();
        return {
          ...base,
          motd: "",
          max: 0,
          registries,
          chunks,
          customPayloads,
          channelsAcked,
          recipesPackets,
          screenPackets,
          slotPackets,
          elapsedMs: Date.now() - started,
          chat,
          systemChat,
          terrainReady,
          keepaliveAcked,
          cmdReply: "OK",
          ...(opts.testMove ? { moveOk } : {}),
          ...(opts.testChest ? { chestOk } : {}),
          ...(opts.testDim ? { dimOk, dimName } : {}),
        };
      }
    }
  } finally {
    socket.destroy();
  }
}

export async function runProbe(opts: ProbeOpts): Promise<ProbeResult> {
  const { clients, cmds, loader, protocol, fml, fml3 } = validateOpts(opts);
  const started = Date.now();
  // Concurrent clients: settle every socket before failing so cleanup is
  // deterministic, then fail if ANY client failed.
  const settled = await Promise.allSettled(
    Array.from({ length: clients }, (_, i) => runOneProbe(opts, i, clients, cmds, loader, protocol, fml, fml3)),
  );
  const results: ProbeResult[] = [];
  for (const s of settled) {
    if (s.status === "rejected") throw s.reason instanceof Error ? s.reason : new ProbeError(String(s.reason));
    results.push(s.value);
  }
  const elapsedMs = Date.now() - started;
  return {
    status: "OK",
    protocol,
    mode: opts.mode,
    ...(protocol === PROTOCOL_1_12_2 ? { fml, fmlMods: Math.min(...results.map((r) => r.fmlMods ?? 0)) } : {}),
    ...(protocol === PROTOCOL_1_20_1 ? { fml3, fml3Mods: Math.min(...results.map((r) => r.fml3Mods ?? 0)) } : {}),
    loader,
    clients,
    motd: results[0].motd,
    max: results[0].max,
    // Worst-client minima: every concurrent client must meet the bar.
    registries: Math.min(...results.map((r) => r.registries)),
    chunks: Math.min(...results.map((r) => r.chunks)),
    customPayloads: Math.min(...results.map((r) => r.customPayloads ?? 0)),
    channelsAcked: Math.min(...results.map((r) => r.channelsAcked ?? 0)),
    recipesPackets: Math.min(...results.map((r) => r.recipesPackets ?? 0)),
    screenPackets: Math.min(...results.map((r) => r.screenPackets ?? 0)),
    slotPackets: Math.min(...results.map((r) => r.slotPackets ?? 0)),
    elapsedMs,
    chat: results[0].chat,
    systemChat: results[0].systemChat,
    terrainReady: results.every((r) => r.terrainReady),
    keepaliveAcked: results.every((r) => r.keepaliveAcked),
    cmdReply: opts.mode === "play" ? "OK" : "SKIP",
    ...(opts.testMove ? { moveOk: results.every((r) => r.moveOk === true) } : {}),
    ...(opts.testChest ? { chestOk: results.every((r) => r.chestOk === true) } : {}),
    ...(opts.testDim ? { dimOk: results.every((r) => r.dimOk === true), dimName: results[0].dimName } : {}),
  };
}

export function formatVerdict(r: ProbeResult): string {
  const loader = r.loader ?? "vanilla";
  const customPayloads = r.customPayloads ?? 0;
  const fmlPart = r.protocol === PROTOCOL_1_12_2 || r.fml !== undefined || r.fmlMods !== undefined
    ? ` fml=${r.fml ?? false} fml_mods=${r.fmlMods ?? 0}`
    : "";
  const fml3Part = r.protocol === PROTOCOL_1_20_1 || r.fml3 !== undefined || r.fml3Mods !== undefined
    ? ` fml3=${r.fml3 ?? false} fml3_mods=${r.fml3Mods ?? 0}`
    : "";
  if (r.mode === "status") {
    return `client-probe: status=${r.status} clients=${r.clients ?? 1} protocol=${r.protocol}${fmlPart}${fml3Part} loader=${loader} custom_payloads=${customPayloads} motd=${JSON.stringify(r.motd)} max=${r.max} registries=${r.registries} chunks=${r.chunks} elapsed_ms=${r.elapsedMs}`;
  }
  const extras = [
    r.moveOk !== undefined ? `move_ok=${r.moveOk}` : "",
    r.chestOk !== undefined ? `chest_ok=${r.chestOk}` : "",
    r.dimOk !== undefined ? `dim_ok=${r.dimOk}` : "",
  ].filter(Boolean).join(" ");
  const extraPart = extras ? ` ${extras}` : "";
  return `client-probe: status=${r.status} clients=${r.clients ?? 1} protocol=${r.protocol}${fmlPart}${fml3Part} loader=${loader} custom_payloads=${customPayloads} registries=${r.registries} chunks=${r.chunks} terrain_ready=${r.terrainReady ?? false} keepalive_acked=${r.keepaliveAcked ?? false} cmd_reply=${r.cmdReply ?? (r.chat ? "OK" : "SKIP")}${extraPart} elapsed_ms=${r.elapsedMs}`;
}

