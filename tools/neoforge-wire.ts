/** Capture a real stock NeoForge handshake and a mandatory-channel rejection. */
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { Bot, discoverServerNeoforgeChannels } from "./bot/bot.ts";
import { Reader } from "./bot/proto.ts";
import { parseSetupFailed, parseModdedQuery, neoforgeInternalChannels, encodeModdedQuery, PROTO_PLAY, nfChannels, serializeNfChannels, cloneNfChannels } from "./bot/neoforge.ts";
import { linkTree } from "./lib/proc.ts";
import { main } from "./lib/run.ts";
import { Server, freePort } from "./lib/server.ts";

const runs = resolve(import.meta.dir, "../.runs");
const source = resolve(process.argv[2]);
assert.equal(resolve(source, ".."), runs);
const dir = mkdtempSync(join(runs, "nf-wire-"));
console.log(dir);
linkTree(join(source, "libraries"), join(dir, "libraries"));
// --horizon routes every configuration payload through the production connection hook.
const horizon = process.argv.includes("--horizon");
if (horizon) {
  const client = resolve(import.meta.dir,"../../mc-client-hyper");
  process.env.HORIZON_OFFER = join(dir,"offer.bin");
  const build = Bun.spawnSync(["cargo","build","--locked","-p","horizon-mmt-net","--example","loader_offer","--message-format=json"],{cwd:client});
  assert.ok(build.success,build.stderr.toString());
  const binary = build.stdout.toString().trim().split("\n").map(line=>JSON.parse(line))
    .find(row=>row.target?.name==="loader_offer" && row.executable)?.executable;
  assert.ok(binary);
  process.env.HORIZON_HANDLER = binary;
  const generate = Bun.spawnSync([binary,process.env.HORIZON_OFFER],{cwd:client});
  assert.ok(generate.success,generate.stderr.toString());
}
const offer = process.env.HORIZON_OFFER ? Buffer.from(await Bun.file(process.env.HORIZON_OFFER).bytes()) : undefined;
const offered = offer && parseModdedQuery(new Reader(offer));
if (offered) assert.deepEqual(encodeModdedQuery(offered),offer);
const slice = process.argv.slice(3).find(arg=>arg!=="--horizon");
if (slice) {
  const manifest = await Bun.file(resolve(import.meta.dir, "../../mc-client-hyper/fixtures/golden/tier1/manifest.json")).json();
  mkdirSync(join(dir,"mods"));
  for (const jar of manifest.jars) {
    const source = join(slice,jar.file);
    const dest = join(dir,"mods",jar.file);
    copyFileSync(source,dest);
    assert.equal(new Bun.CryptoHasher("sha256").update(await Bun.file(dest).bytes()).digest("hex"),jar.sha256);
  }
}
const java = process.env.NEO_JAVA ?? join(homedir(), "curseforge/minecraft/Install/java/Jre_21/bin/java.exe");
await main("nf-wire", {}, async context => {
  await context.lease({wait:false});
  const port = await freePort();
  const server = new Server(context, {
    id:"neo", dir, java, jvmArgs:["-Xmx2G"], port, rconPort:port+1, cpuQuotaPct:400, memoryMaxMb:3072,
    launch:["@libraries/net/neoforged/neoforge/21.1.268/win_args.txt","nogui"],
    properties:{"level-seed":4242, "view-distance":3, "simulation-distance":3, "enforce-secure-profile":false},
  });
  await server.start();
  try {
    const learned = slice ? await discoverServerNeoforgeChannels("127.0.0.1",port,"1.21.1",console.log)
      : neoforgeInternalChannels();
    for (const name of offer ? ["HorizonOffer"] : ["NeoProbe", "MissingProbe", "WrongVersion", "WrongFlow", "OptionalProbe", ...(slice ? ["EmptyProbe"] : [])]) {
      const control = name === "MissingProbe";
      const channels = offered ?? ( name === "EmptyProbe" ? nfChannels() : cloneNfChannels(learned));
      const missing = "probe:required";
      if (control) channels.get(PROTO_PLAY)!.set(missing, {id:missing, version:"1", optional:false});
      if (name === "WrongVersion" || name === "WrongFlow") {
        const component = channels.get(PROTO_PLAY)!.get("neoforge:advanced_add_entity")!;
        if (name === "WrongVersion") component.version = "999";
        else component.flow = 0;
      }
      if (name === "OptionalProbe") {
        const id = "probe:unknown";
        channels.get(PROTO_PLAY)!.set(id,{id,version:"1",optional:true});
      }
      const packets: {channel:string, hex:string}[] = [];
      const handler = offer && process.env.HORIZON_HANDLER
        ? spawn(process.env.HORIZON_HANDLER, ["--stdio"], {stdio:["pipe","pipe","inherit"]}) : undefined;
      const replies:string[] = [];
      // A pong overtaking the query response silently selects vanilla on a bare loader.
      let pending = 0;
      const barriers: (()=>void)[] = [];
      let sendReply: ((id:string,data:Buffer)=>void) | undefined;
      if (handler) createInterface({input:handler.stdout}).on("line", line=>{
        const result = JSON.parse(line);
        if (result) {
        const [id,bytes] = result;
        const data = Buffer.from(bytes);
        if (id==="neoforge:register") assert.deepEqual(data,offer);
        replies.push(id);
        sendReply!(id,data);
        }
        if (--pending === 0) for (const send of barriers.splice(0)) send();
      });
      const bot = new Bot({name, host:"127.0.0.1", port, version:"1.21.1", viewDistance:3, chunksPerTick:10,
        neoforge:channels,
        afterConfigurationPayloads:handler ? send=>{ if (pending) barriers.push(send); else send(); } : undefined,
        configurationHandler:handler ? (id,body,send)=>{
          pending++; sendReply=send;
          handler.stdin.write(JSON.stringify([id,[...body]])+"\n");
        } : undefined, onConfiguration(packet, bytes) {
          if (packet !== "custom_payload") return;
          const reader = new Reader(bytes);
          packets.push({channel:reader.str(), hex:reader.rest().toString("hex")});
        }});
      try {
        const outcome = await new Promise<string>((accept,reject) => {
          const timer = setTimeout(() => reject(Error("join timeout")), 30000);
          const finish = (value:string) => {clearTimeout(timer); accept(value)};
          bot.onSpawn = () => finish("spawn");
          bot.onClose = reason => finish(reason);
          bot.start().catch(reject);
        });
        const query = encodeModdedQuery(channels).toString("hex");
        if (offer) assert.equal(query, offer.toString("hex"));
        await Bun.write(join(dir,name+".json"), JSON.stringify({query,packets,outcome,replies,channels:serializeNfChannels(channels)},null,2));
        console.log(name, outcome, packets.map(p=>p.channel));
        assert.ok(packets.some(p=>p.channel==="neoforge:register"));
        if (name === "WrongVersion" || name === "WrongFlow") {
          assert.ok(outcome === "spawn" || outcome.includes("neoforge:advanced_add_entity"),outcome);
        } else if (handler && slice && outcome.startsWith("config disconnect:")) {
          const missing = [...learned.get(PROTO_PLAY)!.values()].filter(c=>!c.optional && !channels.get(PROTO_PLAY)?.has(c.id));
          assert.ok(missing.length>0);
          const failed = packets.find(p=>p.channel==="neoforge:modded_network_setup_failed");
          assert.ok(failed);
          const reasons = parseSetupFailed(new Reader(Buffer.from(failed.hex,"hex")));
          assert.deepEqual(reasons.map(r=>r.id).sort(), missing.map(c=>c.id).sort());
          assert.ok(reasons.every(r=>r.kind==="missing.server.client"), JSON.stringify(reasons));
          assert.deepEqual(replies,["neoforge:register"]);
          console.log("Rejected by stock for",missing.length,"unimplemented required channels");
        } else if (name === "EmptyProbe") {
          assert.ok(outcome === "spawn" || outcome.includes("missing.server.client"),outcome);
        } else if (control) assert.ok(outcome.includes(missing));
        else {
          assert.equal(outcome,"spawn");
          if (handler) assert.deepEqual(replies,["neoforge:register","minecraft:register","neoforge:frozen_registry_sync_completed","neoforge:known_registry_data_maps_reply","neoforge:extensible_enum_ack","neoforge:feature_flags_ack"]);
          assert.ok(packets.some(p=>p.channel==="neoforge:network"));
        }
      } finally {handler?.stdin.end(); bot.close("done")}
    }
  } finally {await server.stop()}
});

