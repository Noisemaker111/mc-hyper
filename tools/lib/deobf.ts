// Renames obfuscated (vanilla) or SRG (Forge) frames in async-profiler collapsed stacks to Mojang names, using Mojang's
// own ProGuard mappings (and Forge's tsrg2 obf->srg file). Frames must carry signatures (asprof --sig) to pick overloads.
import { readFileSync } from "node:fs";

const PRIM: Record<string, string> = { void: "V", boolean: "Z", byte: "B", char: "C", short: "S", int: "I", long: "J", float: "F", double: "D" };

export class Deobf {
  cls = new Map<string, string>(); // obf internal name -> named internal name
  private named2obf = new Map<string, string>();
  meth = new Map<string, string>(); // "obfCls.obfName(obfDesc)" -> named method; also "obfCls.obfName" when unique
  srg = new Map<string, string>(); // "m_8793_" -> named

  constructor(proguardPath: string | undefined, tsrgPath?: string) {
    const lines = proguardPath ? readFileSync(proguardPath, "utf8").split("\n") : []; // no mappings (< 1.14.4): names stay obfuscated
    const pending: [string, string, string, string][] = []; // obfCls, ret, name(args), obf
    let curObf = "";
    for (const l of lines) {
      if (!l || l.startsWith("#")) continue;
      if (!l.startsWith(" ")) {
        const m = l.match(/^(\S+) -> (\S+):$/);
        if (!m) continue;
        const named = m[1].replace(/\./g, "/"), obf = m[2].replace(/\./g, "/");
        this.cls.set(obf, named); this.named2obf.set(named, obf);
        curObf = obf;
        continue;
      }
      const m = l.trim().match(/^(?:\d+:\d+:)?(\S+) (\S+?\(.*?\))(?::\d+:\d+)? -> (\S+)$/);
      if (m) pending.push([curObf, m[1], m[2], m[3]]);
    }
    const count = new Map<string, number>();
    for (const [c, ret, sig, obf] of pending) {
      const name = sig.slice(0, sig.indexOf("("));
      const args = sig.slice(sig.indexOf("(") + 1, -1);
      const desc = "(" + (args ? args.split(",").map((t) => this.desc(t)).join("") : "") + ")" + this.desc(ret);
      this.meth.set(`${c}.${obf}${desc}`, name);
      const k = `${c}.${obf}`;
      count.set(k, (count.get(k) ?? 0) + 1);
      this.meth.set(k, count.get(k)! > 1 ? "?" : name);
    }
    if (tsrgPath) {
      let cur = "";
      for (const l of readFileSync(tsrgPath, "utf8").split("\n")) {
        if (!l || l.startsWith("tsrg")) continue;
        if (!l.startsWith("\t")) { cur = l.split(" ")[0]; continue; }
        if (l.startsWith("\t\t")) continue;
        const p = l.trim().split(" ");
        if (p.length === 3 && p[2].startsWith("m_")) {
          const named = this.meth.get(`${cur}.${p[0]}${p[1]}`);
          if (named) this.srg.set(p[2], named);
        }
      }
    }
  }

  private desc(t: string): string {
    let dims = "";
    while (t.endsWith("[]")) { dims += "["; t = t.slice(0, -2); }
    if (PRIM[t]) return dims + PRIM[t];
    const internal = t.replace(/\./g, "/");
    return dims + "L" + (this.named2obf.get(internal) ?? internal) + ";";
  }

  /** One collapsed frame, e.g. "aqs.a(Lbxx;)V_[j]" or "net/minecraft/server/level/ServerLevel.m_8793_(...)V". */
  frame(f: string): string {
    const suffix = f.match(/_\[[a-z0-9]\]$/)?.[0] ?? "";
    const core = suffix ? f.slice(0, -suffix.length) : f;
    const paren = core.indexOf("(");
    // A hidden class (lambda forms, the agent's generated ops, the event bus's listeners) carries ".0x<address>" per JVM.
    const head = (paren >= 0 ? core.slice(0, paren) : core).replace(/\.0x[0-9a-f]+(?=\.)/, "");
    const desc = paren >= 0 ? core.slice(paren).replace(/\|/g, ";").replace(/\./g, "/") : "";
    const dot = head.lastIndexOf(".");
    if (dot < 0) return f;
    const c = head.slice(0, dot).replace(/\./g, "/"), m = head.slice(dot + 1);
    if (m.startsWith("m_") && this.srg.has(m)) return `${this.short(c)}.${this.srg.get(m)}${suffix}`;
    const named = this.cls.get(c);
    // Not an obfuscated name: already Mojang-named at runtime (NeoForge 1.20.5+, Fabric with Mojang names) or a JDK or
    // mod class. Give it the same short form as a renamed frame, or every stage rule misses it (ATM10's Super-Heavy
    // profile filed 96% of the main thread as "idle" because ChunkMap$TrackedEntity stayed a full slash path).
    if (!named) return /^[\w$]+(\/[\w$]+)+$/.test(c) ? `${this.short(c)}.${m}${suffix}` : paren >= 0 ? `${head}${suffix}` : f;
    let mn = this.meth.get(`${c}.${m}${desc}`) ?? this.meth.get(`${c}.${m}`);
    if (!mn || mn === "?") mn = m;
    return `${this.short(named)}.${mn}${suffix}`;
  }

  private short(internal: string) {
    const n = this.cls.get(internal) ?? internal;
    return n.startsWith("net/minecraft/") || n.startsWith("com/mojang/") ? n.slice(n.lastIndexOf("/") + 1) : n.replace(/\//g, ".");
  }
}
