// Forge FML3 login handshake (Forge 1.18-1.20.1): mirror the server's mod list and channel versions back, ack everything else.
// Wire format from net.minecraftforge.network.{LoginWrapper,HandshakeMessages}: fml:loginwrapper wraps (inner channel, varint len, bytes);
// fml:handshake bytes are (u8 discriminator, message). 1 = S2CModList, 2 = C2SModListReply, 99 = C2SAcknowledge.
import { Reader, Writer } from "./proto.ts";

export class FmlHandshake {
  modCount = 0;
  constructor(private respond: (tx: number, data: Buffer | null) => void, private log?: (m: string) => void) {}

  handles(channel: string) { return channel === "fml:loginwrapper"; }

  onQuery(tx: number, _channel: string, data: Buffer) {
    const r = new Reader(data);
    const inner = r.str();
    const len = r.varInt();
    const body = new Reader(r.bytes(len));
    const wrap = (payload: Buffer) => new Writer().str(inner).varInt(payload.length).push(payload).done();
    if (inner !== "fml:handshake") {
      const rule = MOD_LOGIN_REPLIES[inner];
      const payload = body.rest();
      if (rule && payload[0] === rule.query) {
        // a client with the same config answers with the same fields under the reply index
        const reply = Buffer.from(payload);
        reply[0] = rule.reply;
        this.respond(tx, wrap(reply));
        return;
      }
      // Unknown mod login channel: answer "not understood" and let the server decide (most mods accept it).
      this.log?.(`fml: unknown login channel ${inner} (index ${payload[0]}), answering not-understood`);
      this.respond(tx, null);
      return;
    }
    const disc = body.u8();
    if (disc === 1) {
      const mods = list(body, (b) => b.str());
      const channels = list(body, (b) => [b.str(), b.str()] as const);
      const registries = list(body, (b) => b.str());
      this.modCount = mods.length;
      const w = new Writer().u8(2);
      w.varInt(mods.length); for (const m of mods) w.str(m);
      w.varInt(channels.length); for (const [c, v] of channels) w.str(c).str(v);
      w.varInt(registries.length); for (const reg of registries) w.str(reg).str("1.0");
      this.log?.(`fml: server has ${mods.length} mods, ${channels.length} channels, ${registries.length} synced registries`);
      this.respond(tx, wrap(w.done()));
    } else {
      this.respond(tx, wrap(new Writer().u8(99).done()));
    }
  }
}

/** Mod login queries that must be answered (the server kicks on "not understood"): SimpleChannel index of the query and
 * of the client's reply, whose fields equal the query's. Zeta (Quark's library): S2CLoginFlag 98 -> C2SLoginFlag 99,
 * both {BitSet flags, int expectedLength, int expectedHash} (ZetaModInternalNetwork, Zeta 1.0-31). */
const MOD_LOGIN_REPLIES: Record<string, { query: number; reply: number }> = {
  "zeta:main": { query: 98, reply: 99 },
};

function list<T>(r: Reader, f: (r: Reader) => T): T[] {
  const n = r.varInt();
  const out: T[] = [];
  for (let i = 0; i < n; i++) out.push(f(r));
  return out;
}
