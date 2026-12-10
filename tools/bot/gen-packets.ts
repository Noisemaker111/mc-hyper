// Generates tools/bot/packets.json (packet name -> id per protocol state and direction) from PrismarineJS minecraft-data.
// Run: bun tools/bot/gen-packets.ts 1.20.1 1.21.1   (adds or refreshes those versions; the bot never fetches at runtime)
const RAW = "https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data";
const out = new URL("./packets.json", import.meta.url).pathname;
const versions = process.argv.slice(2);
if (!versions.length) throw new Error("usage: bun tools/bot/gen-packets.ts <mc version>...");

const table: Record<string, any> = (await Bun.file(out).exists()) ? await Bun.file(out).json() : {};
const paths = await (await fetch(`${RAW}/dataPaths.json`)).json();
for (const v of versions) {
  const p = paths.pc[v];
  if (!p) throw new Error(`minecraft-data has no ${v}`);
  const proto = await (await fetch(`${RAW}/${p.protocol}/protocol.json`)).json();
  const ver = await (await fetch(`${RAW}/${p.version}/version.json`)).json();
  const entry: any = { protocol: ver.version, states: {} };
  for (const [state, body] of Object.entries<any>(proto)) {
    if (state === "types") continue;
    for (const dir of ["toClient", "toServer"]) {
      const mappings = body[dir]?.types?.packet?.[1]?.[0]?.type?.[1]?.mappings;
      if (!mappings) continue;
      const byName: Record<string, number> = {};
      for (const [id, name] of Object.entries<string>(mappings)) byName[name] = parseInt(id, 16);
      (entry.states[state] ??= {})[dir] = byName;
    }
  }
  table[v] = entry;
  console.log(`${v}: protocol ${entry.protocol}, states ${Object.keys(entry.states).join(",")}`);
}
await Bun.write(out, JSON.stringify(table, null, 1) + "\n");
