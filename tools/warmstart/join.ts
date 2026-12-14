// One protocol bot joins a server and keeps a fingerprint of what a client is told at login: every configuration-phase
// packet (registries, tags, feature flags, known packs, NeoForge's registry, config and data-map sync payloads) and the
// play-phase recipes, command tree and tags. Two servers whose fingerprints match hand every client the same
// registries, recipes, tags and synced configs, which is how a restored server is checked against a fresh boot of the
// same pack without any per-mod code.
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Bot } from "../bot/bot.ts";
import { deserializeNfChannels } from "../bot/neoforge.ts";
import { Reader } from "../bot/proto.ts";

const PLAY_KEYS = new Set(["declare_recipes", "declare_commands", "tags", "unlock_recipes"]);
/** Per-connection values, not server state: keep-alive ids and pings carry nonces. */
const VOLATILE = new Set(["configuration/keep_alive", "configuration/ping"]);

/** Per kind of packet: how many, their bytes, `sha1` over them in arrival order and `set` over their sorted hashes. */
export interface JoinResult { joinS: number; spawned: boolean; closeReason: string; keys: Record<string, { n: number; bytes: number; sha1: string; set: string }> }

export interface ChannelSet { channels: Record<string, unknown>; adhoc?: string[] }

/** Joins one bot, waits until it is placed in the world (or `timeoutS`), then 2 s for trailing login packets. */
export async function joinFingerprint(host: string, port: number, version: string, nf: ChannelSet | undefined, timeoutS = 600, log?: (m: string) => void, rawDir?: string): Promise<JoinResult> {
  if (rawDir) mkdirSync(rawDir, { recursive: true });
  const seen = new Map<string, { n: number; bytes: number; h: ReturnType<typeof createHash>; each: string[] }>();
  const b = new Bot({ host, port, name: "mhwarm", version, neoforge: nf ? deserializeNfChannels(nf.channels as any) : undefined, adhocChannels: nf?.adhoc ?? [], viewDistance: 10, chunksPerTick: 25, log });
  const orig = (b as any).handle.bind(b);
  (b as any).handle = (id: number, r: Reader) => {
    const state = b.state;
    const name = b.inv[state]?.toClient?.[id] ?? `?${id}`;
    if (state === "configuration" || (state === "play" && (PLAY_KEYS.has(name) || name === "custom_payload"))) {
      const body = r.buf.subarray(r.off);
      let key = `${state}/${name}`;
      if (name === "custom_payload") { try { key += `:${new Reader(Buffer.from(body)).str()}`; } catch {} }
      if (!key.endsWith(":neoforge:split") && !VOLATILE.has(key)) {
        const e = seen.get(key) ?? { n: 0, bytes: 0, h: createHash("sha1"), each: [] };
        const canon = name === "tags" ? canonicalTags(body) : body;
        e.n++; e.bytes += body.length; e.h.update(canon); e.each.push(createHash("sha1").update(canon).digest("hex"));
        if (rawDir) writeFileSync(join(rawDir, `${key.replace(/[^A-Za-z0-9_.-]+/g, "_")}.${e.n}.bin`), body); // for diffing two servers' packets
        seen.set(key, e);
      }
    }
    return orig(id, r);
  };
  const t0 = performance.now();
  let joinS = 0;
  const spawned = new Promise<void>((res) => { b.onSpawn = () => { joinS = (performance.now() - t0) / 1000; res(); }; });
  const closed = new Promise<void>((res) => { b.onClose = () => res(); });
  await b.start();
  await Promise.race([spawned, closed, Bun.sleep(timeoutS * 1000)]); // watch-run: ok (spawn and close are the events; the sleep is the overall bound)
  if (b.spawned) await Promise.race([closed, Bun.sleep(2000)]); // watch-run: ok (trailing login packets: recipes and commands follow the spawn position)
  const result: JoinResult = { joinS: +joinS.toFixed(2), spawned: b.spawned, closeReason: b.closeReason, keys: {} };
  for (const [k, v] of [...seen].sort()) result.keys[k] = { n: v.n, bytes: v.bytes, sha1: v.h.digest("hex"), set: createHash("sha1").update(v.each.sort().join("")).digest("hex") };
  b.close("warmstart join done");
  return result;
}

/** The tags packet is a map of registries to maps of tags, written in hash-map order (which differs between two boots
 * of the same server); the content is what a client gets, so it is compared with both maps sorted by name. Each tag's
 * id list keeps its order (that order comes from the data files). */
function canonicalTags(body: Buffer): Buffer {
  try {
    const r = new Reader(Buffer.from(body));
    const regs: [string, [string, number[]][]][] = [];
    for (let n = r.varInt(); n > 0; n--) {
      const reg = r.str();
      const tags: [string, number[]][] = [];
      for (let t = r.varInt(); t > 0; t--) { const name = r.str(); const ids: number[] = []; for (let k = r.varInt(); k > 0; k--) ids.push(r.varInt()); tags.push([name, ids]); }
      regs.push([reg, tags.sort((x, y) => (x[0] < y[0] ? -1 : 1))]);
    }
    if (r.left) return body;
    return Buffer.from(JSON.stringify(regs.sort((x, y) => (x[0] < y[0] ? -1 : 1))));
  } catch { return body; }
}

/** Keys whose packets differ between two fingerprints (missing on one side counts). The same packets in another order
 * are not a difference: a server sends its registries and config files by iterating hash maps, whose order differs
 * between two boots of the same server (two cold boots of ATM10 disagree in 56 keys on order alone); `orderOnly`
 * names those keys. */
export function fingerprintDiff(a: JoinResult, b: JoinResult): string[] & { orderOnly?: string[] } {
  const out: string[] & { orderOnly?: string[] } = [];
  out.orderOnly = [];
  for (const k of new Set([...Object.keys(a.keys), ...Object.keys(b.keys)])) {
    const x = a.keys[k], y = b.keys[k];
    if (!x || !y) out.push(`${k}: only on ${x ? "the first" : "the second"}`);
    else if ((x.set ?? x.sha1) !== (y.set ?? y.sha1)) out.push(`${k}: ${x.n} packets/${x.bytes} B vs ${y.n}/${y.bytes} B`);
    else if (x.sha1 !== y.sha1) out.orderOnly.push(k);
  }
  return out;
}

/** Compares two dirs of raw login packets (joinFingerprint's rawDir) key by key: "same", "order" (the same packets in
 * another order), or the packets only one side has, with the first differing bytes of the closest pair. */
export function diffPacketDirs(aDir: string, bDir: string) {
  const load = (d: string) => {
    const m = new Map<string, Buffer[]>();
    for (const f of readdirSync(d).sort((x, y) => Number(x.match(/\.(\d+)\.bin$/)?.[1]) - Number(y.match(/\.(\d+)\.bin$/)?.[1]))) {
      const k = f.replace(/\.\d+\.bin$/, "");
      (m.get(k) ?? m.set(k, []).get(k)!).push(readFileSync(join(d, f)));
    }
    return m;
  };
  const A = load(aDir), B = load(bDir);
  const h = (b: Buffer) => createHash("sha1").update(b).digest("hex");
  const out: { key: string; verdict: string; detail?: string }[] = [];
  for (const k of [...new Set([...A.keys(), ...B.keys()])].sort()) {
    const a = A.get(k) ?? [], b = B.get(k) ?? [];
    const ha = a.map(h), hb = b.map(h);
    if (ha.join() === hb.join()) { out.push({ key: k, verdict: "same" }); continue; }
    if ([...ha].sort().join() === [...hb].sort().join()) { out.push({ key: k, verdict: "order" }); continue; }
    const onlyA = a.filter((_, i) => !hb.includes(ha[i])), onlyB = b.filter((_, i) => !ha.includes(hb[i]));
    let detail = `${onlyA.length} packets only in the first, ${onlyB.length} only in the second`;
    if (onlyA[0] && onlyB[0]) {
      const x = onlyA[0], y = onlyB.find((p) => p.length === x.length) ?? onlyB[0];
      let i = 0;
      while (i < Math.min(x.length, y.length) && x[i] === y[i]) i++;
      const ctx = (p: Buffer) => p.subarray(Math.max(0, i - 24), i + 40).toString("latin1").replace(/[^\x20-\x7e]/g, ".");
      detail += `; first pair (${x.length} B / ${y.length} B, same multiset of bytes: ${[...x].sort().join() === [...y].sort().join()}) differs at byte ${i}: "${ctx(x)}" vs "${ctx(y)}"`;
    }
    out.push({ key: k, verdict: "differs", detail });
  }
  return out;
}
