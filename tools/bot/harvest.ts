// Harvests candidate NeoForge channel ids from a server pack's mod jars.
//
// Why: negotiation only ever reveals a server's *mandatory* channels (optional ones are dropped
// silently when the client doesn't declare them), yet mods send on optional channels during the
// configuration phase and right after joining — a real client declares them because it has the same
// mods installed. A bot has no mods, so it declares candidates instead: string constants that a
// class actually passes to a ResourceLocation-creating call (fromNamespaceAndPath, parse, a mod's
// own id()/rl() helper) or to a network-builder registration, under the jar's mod id(s) from
// META-INF/neoforge.mods.toml. Candidates are only declarations: the server drops unmatched
// optional ones and corrects wrong versions/flows via its negotiation failure replies (see
// discoverOptionalChannels in neoforge.ts), so false positives cost nothing but query bytes.
import { inflateRawSync } from "node:zlib";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

interface ZipEntry { name: string; method: number; compSize: number; localOffset: number; data: Buffer }

function zipEntries(buf: Buffer): ZipEntry[] {
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--) if (buf.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
  if (eocd < 0) throw new Error("not a zip (no end of central directory)");
  const count = buf.readUInt16LE(eocd + 10), cdOff = buf.readUInt32LE(eocd + 16);
  const out: ZipEntry[] = [];
  let p = cdOff;
  for (let i = 0; i < count; i++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) break;
    const method = buf.readUInt16LE(p + 10), compSize = buf.readUInt32LE(p + 20);
    const nameLen = buf.readUInt16LE(p + 28), extraLen = buf.readUInt16LE(p + 30), commentLen = buf.readUInt16LE(p + 32);
    const localOffset = buf.readUInt32LE(p + 42);
    const name = buf.subarray(p + 46, p + 46 + nameLen).toString("utf8");
    out.push({ name, method, compSize, localOffset, data: buf });
    p += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

function entryBytes(e: ZipEntry): Buffer {
  const b = e.data, nameLen = b.readUInt16LE(e.localOffset + 26), extraLen = b.readUInt16LE(e.localOffset + 28);
  const start = e.localOffset + 30 + nameLen + extraLen;
  const raw = b.subarray(start, start + e.compSize);
  return e.method === 0 ? Buffer.from(raw) : inflateRawSync(raw);
}

interface CpEntry { tag: number; a: number; b: number; str: string }

export function parseClass(buf: Buffer): { cp: CpEntry[]; codeAlts: Uint8Array[] } {
  const cp: CpEntry[] = [null as any];
  const codeAlts: Uint8Array[] = [];
  if (buf.length < 10 || buf.readUInt32BE(0) !== 0xcafebabe) return { cp, codeAlts };
  const count = buf.readUInt16BE(8);
  let p = 10;
  const utf8 = (i: number) => cp[i]?.str ?? "";
  for (let i = 1; i < count; i++) {
    const tag = buf[p++];
    const e: CpEntry = { tag, a: 0, b: 0, str: "" };
    switch (tag) {
      case 1: { const len = buf.readUInt16BE(p); e.str = buf.subarray(p + 2, p + 2 + len).toString("utf8"); p += 2 + len; break; }
      case 3: case 4: p += 4; break;
      case 5: case 6: p += 8; i++; break;
      case 7: case 8: case 16: case 19: case 20: e.a = buf.readUInt16BE(p); p += 2; break;
      case 9: case 10: case 11: case 12: case 17: case 18: e.a = buf.readUInt16BE(p); e.b = buf.readUInt16BE(p + 2); p += 4; break;
      case 15: p += 3; break;
      default: return { cp, codeAlts };
    }
    cp[i] = e;
    if (p >= buf.length) break;
  }
  try {
    p += 6; // access, this, super
    const ifaces = buf.readUInt16BE(p); p += 2 + 2 * ifaces;
    const skipMembers = (collectCode: boolean) => {
      const n = buf.readUInt16BE(p); p += 2;
      for (let i = 0; i < n; i++) {
        p += 6; // access, name, descriptor
        const ac = buf.readUInt16BE(p); p += 2;
        for (let j = 0; j < ac; j++) {
          const nameIdx = buf.readUInt16BE(p), len = buf.readUInt32BE(p + 2);
          if (collectCode && utf8(nameIdx) === "Code") {
            const codeLen = buf.readUInt32BE(p + 6 + 4);
            codeAlts.push(buf.subarray(p + 6 + 8, p + 6 + 8 + codeLen));
          }
          p += 6 + len;
        }
      }
    };
    skipMembers(false); // fields
    skipMembers(true); // methods
  } catch { /* partial scan is fine */ }
  return { cp, codeAlts };
}

const OP_LEN: Record<number, number> = {};
for (let i = 0x00; i <= 0x0f; i++) OP_LEN[i] = 1;
OP_LEN[0x10] = 2; OP_LEN[0x11] = 3; OP_LEN[0x12] = 2; OP_LEN[0x13] = 3; OP_LEN[0x14] = 3;
for (let i = 0x15; i <= 0x19; i++) OP_LEN[i] = 2;
for (let i = 0x1a; i <= 0x2d; i++) OP_LEN[i] = 1;
for (let i = 0x2e; i <= 0x35; i++) OP_LEN[i] = 1;
for (let i = 0x36; i <= 0x3a; i++) OP_LEN[i] = 2;
for (let i = 0x3b; i <= 0x56; i++) OP_LEN[i] = 1;
for (let i = 0x57; i <= 0x83; i++) OP_LEN[i] = 1;
OP_LEN[0x84] = 3;
for (let i = 0x85; i <= 0x98; i++) OP_LEN[i] = 1;
for (let i = 0x99; i <= 0xa6; i++) OP_LEN[i] = 3;
OP_LEN[0xa7] = 3; OP_LEN[0xa8] = 3; OP_LEN[0xa9] = 2;
OP_LEN[0xb2] = 3; OP_LEN[0xb3] = 3; OP_LEN[0xb4] = 3; OP_LEN[0xb5] = 3;
OP_LEN[0xb6] = 3; OP_LEN[0xb7] = 3; OP_LEN[0xb8] = 3; OP_LEN[0xb9] = 5; OP_LEN[0xba] = 5;
OP_LEN[0xbb] = 3; OP_LEN[0xbc] = 2; OP_LEN[0xbd] = 3; OP_LEN[0xbe] = 1; OP_LEN[0xbf] = 1;
OP_LEN[0xc0] = 3; OP_LEN[0xc1] = 3; OP_LEN[0xc2] = 1; OP_LEN[0xc3] = 1;
OP_LEN[0xc5] = 4; OP_LEN[0xc6] = 3; OP_LEN[0xc7] = 3; OP_LEN[0xc8] = 5; OP_LEN[0xc9] = 5;

const PATH_RE = /^[a-z0-9_][a-z0-9_./-]*$/;
const NS_RE = /^[a-z0-9_][a-z0-9_.-]*$/;
const isPath = (s: string) =>
  s.length >= 2 && s.length <= 80 && PATH_RE.test(s) && !s.includes("..") && !s.endsWith("/") &&
  !/\.(jar|toml|json|png|class|txt|md|log)$/.test(s) && !s.includes("//");

interface ScanResult { fullIds: Set<string>; paths: Set<string>; builderSegments: Set<string>; messageNames: Set<string> }

/** Walks method code: strings passed to ResourceLocation-creating calls, and builder/message names. */
export function scanClass(buf: Buffer): ScanResult {
  const { cp, codeAlts } = parseClass(buf);
  const res: ScanResult = { fullIds: new Set(), paths: new Set(), builderSegments: new Set(), messageNames: new Set() };
  const utf8 = (i: number) => cp[i]?.str ?? "";
  const className = (methIdx: number) => { const c = cp[methIdx]; return c ? utf8(cp[c.a]?.a ?? 0) : ""; };
  const methodInfo = (idx: number) => {
    const m = cp[idx];
    if (!m || (m.tag !== 10 && m.tag !== 11)) return null;
    const nat = cp[m.b];
    return { owner: className(idx), name: nat ? utf8(nat.a) : "", desc: nat ? utf8(nat.b) : "" };
  };
  for (const code of codeAlts) {
    let pending: string[] = [];
    let i = 0;
    while (i < code.length) {
      const op = code[i];
      const ldString = (idx: number) => { const e = cp[idx]; return e?.tag === 8 ? utf8(e.a) : ""; };
      if (op === 0x12) { const s = ldString(code[i + 1] ?? 0); if (s) pending.push(s); i += 2; continue; }
      if (op === 0x13) { const s = ldString((code[i + 1] << 8) | code[i + 2]); if (s) pending.push(s); i += 3; continue; }
      if (op === 0x14) { i += 3; continue; }
      if (op === 0xaa || op === 0xab) break; // tableswitch/lookupswitch: abandon this method's scan
      if (op === 0xc4) { i += 2; continue; } // wide: operand lengths vary; resync best-effort by skipping wide+opcode
      if (op >= 0xb6 && op <= 0xba) {
        const idx = (code[i + 1] << 8) | code[i + 2];
        const mi = methodInfo(idx);
        if (mi) {
          const strings = pending.filter((s) => s.length > 0);
          const last = strings[strings.length - 1];
          const isRL = mi.desc.endsWith("Lnet/minecraft/resources/ResourceLocation;") || (mi.owner.endsWith("ResourceLocation") && mi.name === "<init>")
            || mi.desc.endsWith("Lnet/minecraft/network/protocol/common/custom/CustomPacketPayload$Type;");
          if (isRL && strings.length) {
            for (const s of strings) {
              if (s.includes(":")) {
                const [ns, ...rest] = s.split(":");
                const path = rest.join(":");
                if (NS_RE.test(ns) && isPath(path)) res.fullIds.add(s);
              } else if (isPath(s)) res.paths.add(s);
            }
            if (mi.name.includes("createNetworkBuilder")) { /* handled below */ }
          }
          if (mi.name === "createNetworkBuilder" || mi.name.includes("createNetworkBuilder")) {
            if (last && isPath(last) && !last.includes(":")) res.builderSegments.add(last);
          } else if (/register.*Message/.test(mi.name) && last && isPath(last) && !last.includes(":")) {
            res.messageNames.add(last);
          }
          // strings handed to an RL-returning helper in a builder class are also segments; record all
          // single-string RL paths as potential segments (filtered later by builder presence).
          if (isRL) for (const s of strings) if (isPath(s) && !s.includes(":")) res.builderSegments.add(s);
        }
        if (op !== 0xba) pending = []; // invokedynamic (lambda creation) does not consume earlier stack args here
        i += op === 0xb9 || op === 0xba ? 5 : 3;
        continue;
      }
      i += OP_LEN[op] ?? 1;
    }
  }
  return res;
}

export function harvestJar(buf: Buffer, filename: string): string[] {
  const entries = zipEntries(buf);
  const namespaces = new Set<string>();
  for (const e of entries) {
    if (!/mods\.toml$/.test(e.name)) continue;
    try {
      const text = entryBytes(e).toString("utf8");
      for (const m of text.matchAll(/modId\s*=\s*"([^"]+)"/g)) namespaces.add(m[1]);
    } catch {}
  }
  if (!namespaces.size) {
    const base = filename.replace(/\.jar$/, "").split(/[-_]/)[0].toLowerCase();
    if (/^[a-z0-9_]+$/.test(base)) namespaces.add(base);
  }
  const out = new Set<string>();
  for (const e of entries) {
    // A jar may carry mods of its own, under their own ids.
    if (e.name.startsWith("META-INF/jarjar/") && e.name.endsWith(".jar")) {
      for (const id of harvestJar(entryBytes(e), e.name.slice("META-INF/jarjar/".length))) out.add(id);
      continue;
    }
    if (!e.name.endsWith(".class")) continue;
    let raw: Buffer;
    try { raw = entryBytes(e); } catch { continue; }
    if (!raw.includes("CustomPacketPayload") && !raw.includes("PayloadRegistrar") && !raw.includes("createNetworkBuilder") && !raw.includes("registerConfigurationMessage") && !raw.includes("OwoNetChannel")) continue;
    const scan = scanClass(raw);
    for (const id of scan.fullIds) if (!id.startsWith("minecraft:")) out.add(id);
    const hasBuilder = raw.includes("createNetworkBuilder") && scan.messageNames.size > 0;
    for (const ns of namespaces) {
      if (ns === "minecraft") continue;
      for (const p of scan.paths) out.add(`${ns}:${p}`);
      if (hasBuilder) for (const seg of scan.builderSegments) for (const msg of scan.messageNames) out.add(`${ns}:${seg}/${msg}`);
    }
  }
  return [...out];
}

/** All candidate channel ids from every jar in a mods directory. */
export function harvestModsDir(dir: string): string[] {
  const out = new Set<string>();
  for (const f of readdirSync(dir).filter((f) => f.endsWith(".jar")).sort()) {
    try { for (const id of harvestJar(readFileSync(join(dir, f)), f)) out.add(id); }
    catch (e) { console.error(`[harvest] ${f}: ${(e as Error).message}`); }
  }
  return [...out].sort();
}
