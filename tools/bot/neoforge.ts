// NeoForge 1.21.1 configuration-phase negotiation, read from NeoForge's own network code
// (net.neoforged.neoforge.network.{registration.NetworkRegistry, payload.*, configuration.*} in
// neoforge-21.1.268-universal.jar, and the patched vanilla configuration listeners).
//
// Wire summary (all inside the vanilla custom_payload packet: string channel + body):
// - Server opens configuration with minecraft:unregister, minecraft:register (builtin ids),
//   neoforge:register (ModdedNetworkQueryPayload, empty map: this is the trigger, not a list),
//   then a ping with id 0. A real client answers the query with its own registrations:
//   map<protocol ordinal varint, set<component>> where component is
//   (resource location string, version string, optional? packetflow enum varint, optional bool).
//   Protocol ordinals: HANDSHAKING 0, PLAY 1, STATUS 2, LOGIN 3, CONFIGURATION 4.
//   PacketFlow ordinals: SERVERBOUND 0, CLIENTBOUND 1.
// - Server negotiates its registrations against the client's (NetworkComponentNegotiator):
//   optional components missing on the other side are dropped, mandatory ones must match by id,
//   version and flow. On success it sends neoforge:network (ModdedNetworkPayload: the negotiated
//   setup) and minecraft:register with builtin + configuration ids; a real client answers that
//   minecraft:register (dinnerbone codec: nul-separated "ns:path" strings) so the server records
//   the builtin channels (c:version, c:register, ...) as ad-hoc channels it may send on.
//   On failure it sends neoforge:modded_network_setup_failed (map<id, chat component as NBT>)
//   naming every failing channel, then disconnects. That failure list is how a bot with no mods
//   learns a server's mandatory channels: declare guesses, read the mismatch reasons (they carry
//   the server flow / version as translation arguments), adjust, reconnect. See discover().
// - Configuration tasks then run one at a time, each finished by the client's reply payload:
//   neoforge:frozen_registry_sync_completed, c:version, c:register (play protocol),
//   neoforge:known_registry_data_maps_reply, neoforge:extensible_enum_ack,
//   neoforge:feature_flags_ack. neoforge:config_file needs no reply (the task ends itself).
//   Channel ids below are NeoForge's own registrations (NetworkInitialization, version "1",
//   optional) plus neoforge:split (GenericPacketSplitter).
import { Reader, Writer } from "./proto.ts";

export const PROTO_PLAY = 1, PROTO_CONFIGURATION = 4;
export const FLOW_SERVERBOUND = 0, FLOW_CLIENTBOUND = 1;

export interface NfComponent { id: string; version: string; flow?: number; optional: boolean }
export type NfChannels = Map<number, Map<string, NfComponent>>; // protocol ordinal -> id -> component

export const nfChannels = (): NfChannels => new Map([[PROTO_PLAY, new Map()], [PROTO_CONFIGURATION, new Map()]]);
function put(m: NfChannels, proto: number, c: NfComponent) { (m.get(proto) ?? m.set(proto, new Map()).get(proto)!).set(c.id, { ...c }); }
function mergeInto(dst: NfChannels, src: NfChannels) { for (const [p, comps] of src) for (const c of comps.values()) put(dst, p, c); }
export function cloneNfChannels(m: NfChannels): NfChannels { const out = nfChannels(); mergeInto(out, m); return out; }
export function nfComponent(m: NfChannels, proto: number, id: string) { return m.get(proto)?.get(id); }

/** JSON form of a channel set (for --neoforge-channels files shared between join-check and the swarm). */
export function serializeNfChannels(m: NfChannels): Record<string, NfComponent[]> {
  const out: Record<string, NfComponent[]> = {};
  for (const [p, comps] of m) out[String(p)] = [...comps.values()];
  return out;
}
export function deserializeNfChannels(o: Record<string, NfComponent[]>): NfChannels {
  const out = nfChannels();
  for (const [p, comps] of Object.entries(o)) for (const c of comps) put(out, Number(p), c);
  return out;
}

/** NeoForge's own payload registrations (NetworkInitialization.java + GenericPacketSplitter), version "1", optional. */
export function neoforgeInternalChannels(): NfChannels {
  const m = nfChannels();
  const cb = (id: string) => ({ id: `neoforge:${id}`, version: "1", flow: FLOW_CLIENTBOUND, optional: true });
  const sb = (id: string) => ({ id: `neoforge:${id}`, version: "1", flow: FLOW_SERVERBOUND, optional: true });
  const bi = (id: string) => ({ id: `neoforge:${id}`, version: "1", optional: true });
  for (const c of [
    cb("config_file"), cb("frozen_registry_sync_start"), cb("frozen_registry"), cb("known_registry_data_maps"),
    cb("extensible_enum_data"), cb("feature_flags"), bi("frozen_registry_sync_completed"),
    sb("known_registry_data_maps_reply"), sb("extensible_enum_ack"), sb("feature_flags_ack"), bi("split"),
  ]) put(m, PROTO_CONFIGURATION, c);
  put(m, PROTO_PLAY, { id: "neoforge:split", version: "1", optional: true });
  for (const c of [
    "advanced_add_entity", "advanced_open_screen", "auxiliary_light_data", "registry_data_map_sync",
    "advanced_container_set_data", "custom_time_packet", "sync_attachments",
  ]) put(m, PROTO_PLAY, cb(c));
  return m;
}

/** Channels a NeoForge client registers ad-hoc after negotiation: the builtin payload ids
 * (NetworkRegistry.BUILTIN_PAYLOADS keys) plus the negotiated configuration channels. */
export const BUILTIN_CHANNELS = [
  "minecraft:register", "minecraft:unregister", "neoforge:register", "neoforge:network",
  "neoforge:modded_network_setup_failed", "c:version", "c:register",
];

/** ModdedNetworkQueryPayload body -> channels offered by the sender. */
export function parseModdedQuery(r: Reader): NfChannels {
  const out = nfChannels();
  const n = r.varInt();
  for (let i = 0; i < n; i++) {
    const proto = r.varInt(), count = r.varInt();
    for (let j = 0; j < count; j++) {
      const id = r.str(), version = r.str();
      const flow = r.bool() ? r.varInt() : undefined;
      const optional = r.bool();
      put(out, proto, { id, version, flow, optional });
    }
  }
  return out;
}

/** Channels -> ModdedNetworkQueryPayload body. Both protocols are always present, as in fromRegistry(). */
export function encodeModdedQuery(m: NfChannels): Buffer {
  const w = new Writer().varInt(2);
  for (const proto of [PROTO_PLAY, PROTO_CONFIGURATION]) {
    const comps = [...(m.get(proto)?.values() ?? [])].sort((a, b) => a.id.localeCompare(b.id));
    w.varInt(proto).varInt(comps.length);
    for (const c of comps) {
      w.str(c.id).str(c.version);
      if (c.flow === undefined) w.bool(false); else w.bool(true).varInt(c.flow);
      w.bool(c.optional);
    }
  }
  return w.done();
}

/** ModdedNetworkPayload (neoforge:network) body -> protocol ordinal -> negotiated channel ids. */
export function parseNetworkSetup(r: Reader): Map<number, string[]> {
  const out = new Map<number, string[]>();
  const np = r.varInt();
  for (let i = 0; i < np; i++) {
    const proto = r.varInt(), nc = r.varInt(), ids: string[] = [];
    // entries are (map key id, NetworkChannel(id, chosen version)): the id appears twice
    for (let j = 0; j < nc; j++) { r.str(); ids.push(r.str()); r.str(); }
    out.set(proto, ids);
  }
  return out;
}

/** DinnerboneProtocolUtils.CHANNELS_CODEC: "ns:path\0" per channel, no count prefix. */
export function encodeDinnerbone(channels: Iterable<string>): Buffer {
  return Buffer.from([...channels].map((c) => c + "\0").join(""), "utf8");
}
export function decodeDinnerbone(b: Buffer): string[] {
  return b.toString("utf8").split("\0").filter(Boolean);
}

/** CommonVersionPayload (c:version): varint list of supported common-networking versions. */
export function parseCommonVersion(r: Reader): number[] {
  const n = r.varInt(), out: number[] = [];
  for (let i = 0; i < n; i++) out.push(r.varInt());
  return out;
}
export function encodeCommonVersion(versions: number[]): Buffer {
  const w = new Writer().varInt(versions.length);
  for (const v of versions) w.varInt(v);
  return w.done();
}

/** CommonRegisterPayload (c:register): version varint, protocol id string ("play"), channel set. */
export function parseCommonRegister(r: Reader) {
  const version = r.varInt(), protocol = r.str(), n = r.varInt(), channels: string[] = [];
  for (let i = 0; i < n; i++) channels.push(r.str());
  return { version, protocol, channels };
}
export function encodeCommonRegister(version: number, protocol: string, channels: string[]): Buffer {
  const w = new Writer().varInt(version).str(protocol).varInt(channels.length);
  for (const c of channels) w.str(c);
  return w.done();
}

/** KnownRegistryDataMapsPayload body -> per-registry known data maps. */
export function parseKnownDataMaps(r: Reader) {
  const out: { registry: string; maps: { id: string; mandatory: boolean }[] }[] = [];
  const n = r.varInt();
  for (let i = 0; i < n; i++) {
    const registry = r.str(), count = r.varInt(), maps: { id: string; mandatory: boolean }[] = [];
    for (let j = 0; j < count; j++) maps.push({ id: r.str(), mandatory: r.bool() });
    out.push({ registry, maps });
  }
  return out;
}
/** KnownRegistryDataMapsReplyPayload body mirroring a KnownRegistryDataMapsPayload we received. */
export function encodeKnownDataMapsReply(known: ReturnType<typeof parseKnownDataMaps>): Buffer {
  const w = new Writer().varInt(known.length);
  for (const k of known) {
    w.str(k.registry).varInt(k.maps.length);
    for (const m of k.maps) w.str(m.id);
  }
  return w.done();
}

// --- ModdedNetworkSetupFailedPayload: map<id, Component>, Component = NBT tag (ByteBufCodecs.fromCodec) ---

export interface NfFailure { id: string; kind: string; args: string[]; strings: string[] }

const NF_FAIL_KEYS = [
  "neoforge.network.negotiation.failure.missing.server.client",
  "neoforge.network.negotiation.failure.missing.client.server",
  "neoforge.network.negotiation.failure.flow.client.missing",
  "neoforge.network.negotiation.failure.flow.server.missing",
  "neoforge.network.negotiation.failure.flow.client.mismatch",
  "neoforge.network.negotiation.failure.flow.server.mismatch",
  "neoforge.network.negotiation.failure.version.mismatch",
];

function collectStrings(v: any, out: string[]) {
  if (typeof v === "string") out.push(v);
  else if (Array.isArray(v)) for (const e of v) collectStrings(e, out);
  else if (v && typeof v === "object") for (const e of Object.values(v)) collectStrings(e, out);
}
const argString = (v: any): string => {
  if (typeof v === "string") return v;
  if (v && typeof v === "object" && typeof v.text === "string") return v.text;
  const ss: string[] = []; collectStrings(v, ss); return ss[0] ?? "";
};

/** Classifies one failure component. The component is an NBT tree ({"translate": key, "with": [...]}),
 * possibly wrapped in failure.mod with [mod display name, inner failure]; compound key order in NBT is
 * not document order, so this walks the tree instead of guessing from a string stream. */
export function classifyFailure(id: string, root: any): NfFailure {
  const strings: string[] = []; collectStrings(root, strings);
  const unwrap = (node: any): { key: string; args: string[] } | null => {
    if (Array.isArray(node)) return node.length ? unwrap(node[0]) : null;
    if (!node || typeof node !== "object" || typeof node.translate !== "string") return null;
    if (node.translate.endsWith("failure.mod")) {
      const inner = Array.isArray(node.with) ? node.with[1] : undefined;
      return inner !== undefined ? unwrap(inner) : null;
    }
    return { key: node.translate, args: (Array.isArray(node.with) ? node.with : []).map(argString) };
  };
  const u = unwrap(root);
  if (u && NF_FAIL_KEYS.includes(u.key)) return { id, kind: u.key.slice("neoforge.network.negotiation.failure.".length), args: u.args, strings };
  return { id, kind: "unknown", args: [], strings };
}

export function parseSetupFailed(r: Reader): NfFailure[] {
  const out: NfFailure[] = [];
  const n = r.varInt();
  for (let i = 0; i < n; i++) {
    const id = r.str();
    out.push(classifyFailure(id, readNbtValue(r)));
  }
  return out;
}

/** Server flow implied by a failure, straight from NetworkComponentNegotiator.validateComponent. */
export function failureServerFlow(f: NfFailure): number | undefined | null {
  const flow = (s: string) => (s === "CLIENTBOUND" ? FLOW_CLIENTBOUND : s === "SERVERBOUND" ? FLOW_SERVERBOUND : undefined);
  switch (f.kind) {
    case "flow.client.missing": { const v = flow(f.args[0] ?? ""); return v === undefined ? null : v; }
    case "flow.server.missing": return undefined;
    case "flow.client.mismatch": { const v = flow(f.args[0] ?? ""); return v === undefined ? null : v; }
    case "flow.server.mismatch": { const v = flow(f.args[1] ?? ""); return v === undefined ? null : v; }
    default: return null;
  }
}

export type NfProbeResult = { ok: true; setup?: Map<number, string[]> } | { ok: false; failures: NfFailure[] };

function declaredFor(stage: number, learned: NfChannels): NfChannels {
  const out = neoforgeInternalChannels();
  mergeInto(out, learned.get(PROTO_CONFIGURATION)! instanceof Map ? new Map([[PROTO_CONFIGURATION, learned.get(PROTO_CONFIGURATION)!]]) as NfChannels : out);
  if (stage === 0) out.set(PROTO_PLAY, new Map());
  else mergeInto(out, new Map([[PROTO_PLAY, learned.get(PROTO_PLAY)!]]) as NfChannels);
  return out;
}

/** Learns a server's mandatory NeoForge channels by probing: each failed negotiation names every
 * failing channel (NetworkRegistry sends ModdedNetworkSetupFailedPayload before disconnecting),
 * so a few reconnects converge. The server negotiates CONFIGURATION before PLAY, and a round's
 * failure list for a protocol is complete, which is how the current protocol is tracked: version /
 * flow mismatches belong to it, a fresh all-missing round after it completed belongs to the next.
 * probe() must answer one neoforge:register query with the given channels and report the outcome. */
export async function discoverNeoForgeChannels(
  probe: (m: NfChannels) => Promise<NfProbeResult>,
  log: (m: string) => void = () => {},
): Promise<NfChannels> {
  const learned = nfChannels();
  let stage = 0, frontierComplete = false; // stage 0 = CONFIGURATION, 1 = PLAY (server negotiation order)
  const protoOf = () => (stage === 0 ? PROTO_CONFIGURATION : PROTO_PLAY);
  for (let attempt = 0; attempt < 30; attempt++) {
    const declared = declaredFor(stage, learned);
    const res = await probe(cloneNfChannels(declared));
    if (res.ok) {
      const full = neoforgeInternalChannels();
      if (stage === 0) mergeInto(full, new Map([[PROTO_CONFIGURATION, learned.get(PROTO_CONFIGURATION)!]]) as NfChannels);
      else mergeInto(full, learned);
      log(`neoforge discovery: negotiation ok on attempt ${attempt + 1} (${[...full.values()].reduce((n, m) => n + m.size, 0)} channels declared)`);
      return full;
    }
    if (!res.failures.length) { log("neoforge discovery: probe disconnected with no failure reasons, retrying"); continue; }
    const proto = protoOf();
    const learnedHere = learned.get(proto)!;
    const declaredHere = declared.get(proto)!;
    const allMissing = res.failures.every((f) => f.kind === "missing.server.client");
    const freshMissing = res.failures.filter((f) => f.kind === "missing.server.client" && !declaredHere.has(f.id));
    if (stage === 0 && frontierComplete && allMissing && freshMissing.length && res.failures.every((f) => !declaredHere.has(f.id))) {
      log(`neoforge discovery: configuration passed, learning play channels (${freshMissing.map((f) => f.id).join(", ")})`);
      stage = 1;
    }
    const nowProto = protoOf(), nowLearned = learned.get(nowProto)!;
    let changed = stage === 1 && proto !== nowProto;
    const compFor = (id: string): NfComponent => {
      const cur = nowLearned.get(id) ?? declaredHere.get(id);
      const c: NfComponent = cur ? { ...cur } : { id, version: "1", optional: false };
      nowLearned.set(id, c);
      return c;
    };
    for (const f of res.failures) {
      const before = JSON.stringify(nowLearned.get(f.id) ?? null);
      if (f.kind === "missing.server.client") {
        if (!nowLearned.has(f.id)) compFor(f.id);
      } else if (f.kind === "missing.client.server") {
        // Declared in this protocol but the server has no such channel here. In the configuration
        // stage that means the guess list actually came from the play negotiation (configuration
        // had no mandatory channels): move the entries to play instead of dropping them.
        if (stage === 0 && nowLearned.has(f.id) && !declaredHere.get(f.id)?.optional) {
          const moved = nowLearned.get(f.id)!;
          nowLearned.delete(f.id);
          learned.get(PROTO_PLAY)!.set(f.id, { ...moved, version: "1", flow: undefined, optional: false });
          stage = 1;
          frontierComplete = true;
        } else nowLearned.delete(f.id);
      } else if (f.kind.startsWith("flow.")) {
        const flow = failureServerFlow(f);
        if (flow !== null) compFor(f.id).flow = flow;
      } else if (f.kind === "version.mismatch") {
        if (f.args[1]) compFor(f.id).version = f.args[1];
      } else log(`neoforge discovery: unclassified failure ${f.id} strings=${JSON.stringify(f.strings)}`);
      if (JSON.stringify(nowLearned.get(f.id) ?? null) !== before) changed = true;
    }
    if (res.failures.some((f) => f.kind === "missing.server.client") && stage === protoOf()) frontierComplete = true;
    log(`neoforge discovery attempt ${attempt + 1}: ${res.failures.map((f) => `${f.kind}:${f.id}`).join(" ")}`);
    if (!changed) throw new Error(`neoforge discovery made no progress: ${res.failures.map((f) => `${f.kind} ${f.id} [${f.args.join(", ")}] strings=${JSON.stringify(f.strings)}`).join("; ")}`);
  }
  throw new Error("neoforge discovery: too many attempts");
}

/** Second discovery phase: declare harvested optional candidates (version "1", bidirectional) in both
 * protocols on top of the mandatory set from discoverNeoForgeChannels. Matched candidates with a wrong
 * guess fail negotiation with the server's flow/version in the reason (same as mandatory mismatches);
 * unmatched ones are dropped silently. The server negotiates CONFIGURATION before PLAY, so a failure
 * belongs to the earliest protocol not yet known-good: track that frontier, and when an entry that was
 * already corrected at the frontier fails again, it belongs to the other protocol. On success the
 * negotiated setup (neoforge:network) prunes the declaration to channels the server actually has. */
export async function discoverOptionalChannels(
  probe: (m: NfChannels) => Promise<NfProbeResult>,
  base: NfChannels,
  candidates: string[],
  log: (m: string) => void = () => {},
): Promise<NfChannels> {
  const declared = cloneNfChannels(base);
  for (const id of candidates) for (const proto of [PROTO_CONFIGURATION, PROTO_PLAY]) {
    if (!declared.get(proto)!.has(id)) put(declared, proto, { id, version: "1", optional: true });
  }
  let stage = PROTO_CONFIGURATION;
  const other = (p: number) => (p === PROTO_CONFIGURATION ? PROTO_PLAY : PROTO_CONFIGURATION);
  // Flow and version are corrected in separate rounds (flow is validated first), and the same id may
  // legitimately have different flows/versions in the two protocols, so track them separately: a
  // failure kind already corrected at the frontier protocol must belong to the other protocol.
  const correctedFlow = new Set<string>(), correctedVersion = new Set<string>();
  for (let attempt = 0; attempt < 40; attempt++) {
    const res = await probe(cloneNfChannels(declared));
    if (res.ok) {
      if (res.setup) {
        log(`neoforge optional discovery: setup sizes ${[...res.setup.entries()].map(([pr, ids]) => `proto ${pr}=${ids.length}`).join(", ")}`);
        const pruned = nfChannels();
        for (const [proto, ids] of res.setup) for (const id of ids) {
          const c = nfComponent(declared, proto, id);
          if (c) put(pruned, proto, c);
        }
        const prunedCount = [...pruned.values()].reduce((n, m) => n + m.size, 0);
        const baseCount = [...base.values()].reduce((n, m) => n + m.size, 0);
        log(`neoforge optional discovery: ok on attempt ${attempt + 1}, ${prunedCount} channels negotiated`);
        if (prunedCount >= baseCount) return pruned;
        log(`neoforge optional discovery: setup looks truncated (${prunedCount} < mandatory ${baseCount}); keeping declared set`);
        return declared;
      }
      log(`neoforge optional discovery: ok on attempt ${attempt + 1} (no setup payload to prune by)`);
      return declared;
    }
    if (!res.failures.length) { log("neoforge optional discovery: probe disconnected with no failure reasons, retrying"); continue; }
    let changed = false;
    for (const f of res.failures) {
      const seenSet = f.kind.startsWith("flow.") ? correctedFlow : correctedVersion;
      let proto = stage;
      if (seenSet.has(`${proto}:${f.id}`) && !seenSet.has(`${other(proto)}:${f.id}`)) proto = other(proto);
      if (!declared.get(proto)!.has(f.id) && declared.get(other(proto))!.has(f.id)) proto = other(proto);
      if (proto !== stage) { log(`neoforge optional discovery: frontier now protocol ${proto}`); stage = proto; }
      const map = declared.get(proto)!;
      let comp = map.get(f.id);
      if (f.kind === "missing.server.client") {
        if (!comp) { put(declared, proto, { id: f.id, version: "1", optional: false }); changed = true; }
      } else if (f.kind === "missing.client.server") {
        if (comp) { map.delete(f.id); changed = true; }
      } else if (f.kind.startsWith("flow.")) {
        const flow = failureServerFlow(f);
        if (flow !== null) {
          comp ??= (put(declared, proto, { id: f.id, version: "1", optional: true }), map.get(f.id)!);
          if (comp.flow !== flow) { comp.flow = flow; changed = true; }
          correctedFlow.add(`${proto}:${f.id}`);
        }
      } else if (f.kind === "version.mismatch") {
        if (f.args[1]) {
          comp ??= (put(declared, proto, { id: f.id, version: f.args[1], optional: true }), map.get(f.id)!);
          if (comp.version !== f.args[1]) { comp.version = f.args[1]; changed = true; }
          correctedVersion.add(`${proto}:${f.id}`);
        }
      } else log(`neoforge optional discovery: unclassified failure ${f.id} strings=${JSON.stringify(f.strings)}`);
    }
    log(`neoforge optional discovery attempt ${attempt + 1}: ${res.failures.length} failures, first: ${res.failures.slice(0, 3).map((f) => `${f.kind}:${f.id}`).join(" ")}`);
    if (!changed) throw new Error(`neoforge optional discovery made no progress: ${res.failures.map((f) => `${f.kind} ${f.id} [${f.args.join(", ")}]`).join("; ")}`);
  }
  throw new Error("neoforge optional discovery: too many attempts");
}

/** Reads one unnamed NBT tag (NetworkRegistry failure components) into JS values:
 * string tags -> strings, lists -> arrays, compounds -> objects keyed by tag name. */
export function readNbtValue(r: Reader): any {
  return readNbtPayload(r, r.u8());
}
export function readNbtStrings(r: Reader): string[] {
  const out: string[] = []; collectStrings(readNbtValue(r), out); return out;
}
function nbtUtf(r: Reader): string {
  const len = r.buf.readUInt16BE(r.off); r.off += 2;
  const s = r.buf.subarray(r.off, r.off + len).toString("utf8"); r.off += len;
  return s;
}
function readNbtPayload(r: Reader, type: number): any {
  switch (type) {
    case 0: return null;
    case 1: { const v = r.buf.readInt8(r.off); r.off += 1; return v; }
    case 2: { const v = r.buf.readInt16BE(r.off); r.off += 2; return v; }
    case 3: { const v = r.buf.readInt32BE(r.off); r.off += 4; return v; }
    case 4: { const v = r.buf.readBigInt64BE(r.off); r.off += 8; return v; }
    case 5: { const v = r.buf.readFloatBE(r.off); r.off += 4; return v; }
    case 6: { const v = r.buf.readDoubleBE(r.off); r.off += 8; return v; }
    case 7: { const n = r.buf.readInt32BE(r.off); r.off += 4; const v = r.buf.subarray(r.off, r.off + n); r.off += n; return v; }
    case 8: return nbtUtf(r);
    case 9: {
      const elem = r.u8(), n = r.buf.readInt32BE(r.off); r.off += 4;
      const out: any[] = [];
      for (let i = 0; i < n; i++) out.push(readNbtPayload(r, elem));
      return out;
    }
    case 10: {
      const out: Record<string, any> = {};
      for (;;) { const t = r.u8(); if (t === 0) break; const name = nbtUtf(r); out[name] = readNbtPayload(r, t); }
      return out;
    }
    case 11: { const n = r.buf.readInt32BE(r.off); r.off += 4; const v = Array.from({ length: n }, () => { const x = r.buf.readInt32BE(r.off); r.off += 4; return x; }); return v; }
    case 12: { const n = r.buf.readInt32BE(r.off); r.off += 4; const v = Array.from({ length: n }, () => { const x = r.buf.readBigInt64BE(r.off); r.off += 8; return x; }); return v; }
    default: throw new Error(`NBT tag type ${type}`);
  }
}
