import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { Reader } from "./bot/proto.ts";
import { neoforgeInternalChannels, PROTO_PLAY, serializeNfChannels, parseKnownDataMaps, encodeKnownDataMapsReply } from "./bot/neoforge.ts";

const dir = resolve(process.argv[2]);
const root = resolve(import.meta.dir, "..");
const stock = Bun.spawnSync(["bun","tools/frozen-proof.ts",join(dir,"NeoProbe.json"),resolve(process.argv[3])],{cwd:root});
assert.ok(stock.success,stock.stderr.toString());
const receipt = JSON.parse(stock.stdout.toString());
const oracle = (await Bun.file(receipt.output).json()).registries;
console.log("Stock codecs", receipt.registries, receipt.ids, receipt.malformed_rejected.length,"controls");
for (const name of ["NeoProbe","MissingProbe","WrongVersion","WrongFlow","OptionalProbe"]) {
  const input = Bun.file(join(dir,name+".json"));
  if (!await input.exists() && !["NeoProbe","MissingProbe"].includes(name)) continue;
  const capture = await input.json();
  const channels = neoforgeInternalChannels();
  if (name === "MissingProbe") {
    const id = "probe:required";
    channels.get(PROTO_PLAY)!.set(id, {id, version:"1", optional:false});
    assert.match(capture.outcome, /missing.client.server probe:required/);
  } else if (name === "WrongVersion") assert.match(capture.outcome,/version.mismatch/);
  else if (name === "WrongFlow") assert.match(capture.outcome,/flow.client.mismatch/);
  else assert.equal(capture.outcome,"spawn");
  const file = join(dir,name+"-input.json");
  const map = capture.packets.find((p:{channel:string})=>p.channel==="neoforge:known_registry_data_maps");
  const dataMapReply = map && encodeKnownDataMapsReply(parseKnownDataMaps(new Reader(Buffer.from(map.hex,"hex")))).toString("hex");
  const data = {...capture,channels:capture.channels ?? serializeNfChannels(channels),dataMapReply,oracle};
  await Bun.write(file,JSON.stringify(data));
  const run = (cwd:string,pkg:string,example:string) => {
    const result = Bun.spawnSync(["cargo","run","--locked","-q","-p",pkg,"--example",example,"--",file],{cwd});
    assert.ok(result.success,result.stderr.toString());
    return result.stdout.toString().trim();
  };
  const server = JSON.parse(run(root,"mchyper-mmt","network_probe"));
  if (capture.outcome === "spawn") assert.equal(server.ids,receipt.ids);
  await Bun.write(file,JSON.stringify({...data,digest:server.digest}));
  console.log(name,server.matched,run(resolve(root,"../mc-client-hyper"),"horizon-mmt-net","stock_query"));
}
