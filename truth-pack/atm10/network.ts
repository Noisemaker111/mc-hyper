// The mods' network messages, asked by joining as a NeoForge client does: how the server offers each to a client, and,
// for one a client may send, whether eight empty bytes of it leave the player on the server.
import { Bot, discoverServerNeoforgeChannels } from "../../tools/bot/bot.ts";
import { PROTO_PLAY, PROTO_CONFIGURATION } from "../../tools/bot/neoforge.ts";
import { Writer } from "../../tools/bot/proto.ts";

/** The game port of the server last made ready (server.ts). */
export const game = { port: 0 };
const VERSION = "1.21.1", CLIENTBOUND = 1;

export async function network(things: string[]): Promise<[string, string[]][]> {
  const named = things.map((thing) => { const [protocol, id] = thing.slice("network/".length).split(" ") as [string, string]; return { thing, protocol: protocol === "play" ? PROTO_PLAY : PROTO_CONFIGURATION, id }; });
  const channels = await discoverServerNeoforgeChannels("127.0.0.1", game.port, VERSION, undefined, [...new Set(named.map((n) => n.id))]);
  let joined: Bot | undefined, joins = 0;
  const join = async () => {
    const bot = new Bot({ host: "127.0.0.1", port: game.port, name: `mhnet${joins++}`, version: VERSION, neoforge: channels, viewDistance: 2, chunksPerTick: 10 });
    bot.start().catch(() => bot.close("could not connect"));
    for (let i = 0; !bot.spawned && !bot.closed && i < 600; i++) await Bun.sleep(100);
    return bot.spawned && !bot.closed ? bot : undefined;
  };
  const out: [string, string[]][] = [];
  for (const { thing, protocol, id } of named) {
    const offered = channels.get(protocol)?.get(id);
    const answers = [offered ? `offered version=${offered.version} flow=${offered.flow} optional=${offered.optional}` : "not offered"];
    if (offered && protocol === PROTO_PLAY && offered.flow !== CLIENTBOUND) {
      if (!joined || joined.closed) joined = await join();
      if (!joined) answers.push("no player could join");
      else {
        joined.send("custom_payload", new Writer().str(id).push(Buffer.alloc(8)));
        for (let i = 0; !joined.closed && i < 6; i++) await Bun.sleep(50);
        answers.push(joined.closed ? "dropped" : "kept");
      }
    }
    out.push([thing, answers]);
  }
  joined?.close("asked");
  return out;
}
