import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { neoforgeInternalChannels, PROTO_PLAY, serializeNfChannels } from "./bot/neoforge.ts";

const dir = resolve(process.argv[2]);
for (const name of ["NeoProbe", "MissingProbe"]) {
  const capture = await Bun.file(join(dir, name + ".json")).json();
  const channels = neoforgeInternalChannels();
  if (name === "MissingProbe") {
    const id = "probe:required";
    channels.get(PROTO_PLAY)!.set(id, {id, version:"1", optional:false});
    assert.match(capture.outcome, /missing.client.server probe:required/);
  } else assert.equal(capture.outcome, "spawn");
  const file = join(dir, name + "-input.json");
  await Bun.write(file, JSON.stringify({...capture, channels:capture.channels ?? serializeNfChannels(channels)}));
  const result = Bun.spawnSync(["cargo","run","--locked","-q","-p","horizon-mmt-net","--example","stock_query","--",file],
    {cwd:resolve(import.meta.dir,"../../mc-client-hyper")});
  assert.ok(result.success,result.stderr.toString());
  console.log(name, result.stdout.toString().trim());
}
