// The mods' network messages, asked by joining as a NeoForge client does: how the server offers each to a client, and,
// for one a client may send, whether eight empty bytes of it leave the player on the server.
import { Bot, discoverServerNeoforgeChannels } from "../../tools/bot/bot.ts";
import { PROTO_PLAY, PROTO_CONFIGURATION } from "../../tools/bot/neoforge.ts";
import { Writer } from "../../tools/bot/proto.ts";

/** The game port of the server last made ready (server.ts), and how many players ask at once. */
export const game = { port: 0, players: 8 };
const VERSION = "1.21.1", CLIENTBOUND = 1;

export async function network(things: string[]): Promise<[string, string[]][]> {
  const named = things.map((thing) => { const [protocol, id] = thing.slice("network/".length).split(" ") as [string, string]; return { thing, protocol: protocol === "play" ? PROTO_PLAY : PROTO_CONFIGURATION, id }; });
  const channels = await discoverServerNeoforgeChannels("127.0.0.1", game.port, VERSION, undefined, [...new Set(named.map((n) => n.id))]);
  let joins = 0, failed = 0;
  const join = async () => {
    const bot = new Bot({ host: "127.0.0.1", port: game.port, name: `mhnet${joins++}`, version: VERSION, neoforge: channels, viewDistance: 2, chunksPerTick: 10 });
    bot.start().catch(() => bot.close("could not connect"));
    for (let i = 0; !bot.spawned && !bot.closed && i < 600; i++) await Bun.sleep(100);
    return bot.spawned && !bot.closed ? bot : undefined;
  };
  const out: [string, string[]][] = [];
  // Several players at once, each its own: a message that drops one leaves the others on.
  const left = [...named];
  await Promise.all(Array.from({ length: game.players }, async () => {
    let joined: Bot | undefined;
    for (let next = left.shift(); next; next = left.shift()) {
      const { thing, protocol, id } = next, offered = channels.get(protocol)?.get(id);
      const answers = [offered ? `offered version=${offered.version} flow=${offered.flow} optional=${offered.optional}` : "not offered"];
      if (offered && protocol === PROTO_PLAY && offered.flow !== CLIENTBOUND) {
        // A server no player can join is not tried once for every message.
        if ((!joined || joined.closed) && failed < 24) (joined = await join()), (failed = joined ? 0 : failed + 1);
        if (joined && !joined.closed) {
          joined.send("custom_payload", new Writer().str(id).push(Buffer.alloc(8)));
          for (let i = 0; !joined.closed && i < 20; i++) await Bun.sleep(50);
          answers.push(joined.closed ? "dropped" : "kept");
        }
      }
      out.push([thing, answers]);
    }
    joined?.close("asked");
  }));
  return out;
}
