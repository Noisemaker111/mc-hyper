// A long-lived server you can type commands into from other shells: for looking up how a mod's blocks behave
// (`data get block`, `setblock ... {nbt}`) while writing a base builder, without paying a modpack boot per question.
//   bun tools/base/console.ts serve [--target pack:atm10-8.7] [--world <world dir to copy>]
//   bun tools/base/console.ts "data get block 0 64 0" "setblock 1 64 0 minecraft:barrel"   (one answer per command)
//   bun tools/base/console.ts --file cmds.txt        (every line typed on the console in one batch, like the builder)
//   bun tools/base/console.ts --build [--base pipes=500,drawers=200,...]   (plan, build and prove the lived-in base)
//   bun tools/base/console.ts stop
// The server is a child of the serve run (tools/lib/run.ts): Ctrl-C or `stop` stops it with the one stop sequence.
// Correctness only (it takes the host's server slot, not the measured-run lease): never time anything through it.
import { parseArgs } from "node:util";
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { resolveTarget } from "../targets.ts";
import { ROOT } from "../lib/fetch.ts";
import { prepareServer, startServer } from "../lib/launch.ts";
import { copyWorld } from "../lib/world.ts";
import { main } from "../lib/run.ts";
import type { Server } from "../lib/server.ts";
import { typeBatch, buildBase, checkIds } from "./build.ts";
import { planBase, withOverrides } from "./plan.ts";
import { SCENARIOS } from "../targets.ts";

const SOCK = join(ROOT, ".runs", "base-console.sock");
const { values: a, positionals } = parseArgs({
  allowPositionals: true,
  options: { target: { type: "string", default: "pack:atm10-8.7" }, world: { type: "string" }, file: { type: "string" }, keep: { type: "boolean", default: false }, build: { type: "boolean", default: false }, base: { type: "string", default: "" }, "settle-s": { type: "string", default: "30" } },
});

async function client(lines: string[], mode: "rcon" | "batch" | "build") {
  if (!existsSync(SOCK)) { console.error(`no console server (${SOCK}); start one: bun tools/base/console.ts serve`); process.exit(2); }
  let buf = "";
  const done = new Promise<void>((res) => {
    Bun.connect({ unix: SOCK, socket: {
      open: (s) => { s.write(JSON.stringify({ mode, lines }) + "\n"); },
      data: (_s, d) => { buf += Buffer.from(d).toString(); },
      close: () => res(),
      error: () => res(),
    } });
  });
  await done;
  for (const l of buf.split("\n").filter(Boolean)) { const m = JSON.parse(l); console.log(m.cmd ? `> ${m.cmd}\n${m.out}` : m.out); }
}

if (positionals[0] !== "serve") {
  if (a.build) await client([a.base!, a["settle-s"]!], "build");
  else if (a.file) await client(readFileSync(a.file, "utf8").split("\n").filter((l) => l.trim() && !l.startsWith("#")), "batch");
  else await client(positionals, "rcon");
  process.exit(0);
}

await main("base-console", {}, async (run) => {
  const t = await resolveTarget(a.target!);
  const prep = await prepareServer(t);
  await run.lease({ wait: false }); // the host's one game-server slot (lock.ts), held while the console server lives
  const dir = join(ROOT, ".runs", "console", run.id);
  mkdirSync(dir, { recursive: true });
  if (prep.prepareDir) await prep.prepareDir(dir);
  if (a.world) copyWorld(a.world, join(dir, "world"));
  if (!a.keep) run.defer(() => rmSync(dir, { recursive: true, force: true }));
  const server: Server = await startServer(run, { id: `console-${run.id.slice(-4)}`, t, prep, dir, extraJvm: [], probeOut: join(dir, "probe.jsonl"), cpus: 4, properties: { "allow-flight": true, "view-distance": 6, "simulation-distance": 6 } });
  rmSync(SOCK, { force: true });
  let stop!: () => void;
  const stopped = new Promise<void>((r) => { stop = r; });
  const listener = Bun.listen({ unix: SOCK, socket: {
    data: async (sock, d) => {
      const req = JSON.parse(Buffer.from(d).toString().trim());
      if (req.lines[0] === "stop") { sock.end(); stop(); return; }
      try {
        if (req.mode === "build") {
          const plan = planBase(withOverrides(SCENARIOS["lived-in"].base!, req.lines[0]), { x: 0, z: 0 });
          checkIds(plan, join(dir, "mods"));
          sock.write(JSON.stringify({ out: JSON.stringify(await buildBase(server, plan, run.log, Number(req.lines[1]))) }) + "\n");
        } else if (req.mode === "batch") sock.write(JSON.stringify({ out: await typeBatch(server, req.lines) }) + "\n");
        else for (const cmd of req.lines) sock.write(JSON.stringify({ cmd, out: await server.rcon!.cmd(cmd) }) + "\n");
      } catch (e) { sock.write(JSON.stringify({ out: `error: ${(e as Error).message}` }) + "\n"); }
      sock.end();
    },
  } });
  run.defer(() => { listener.stop(true); rmSync(SOCK, { force: true }); });
  run.log(`console ready: bun tools/base/console.ts "<command>"  (server dir ${dir}, port ${server.spec.port})`);
  await Promise.race([stopped, server.child!.died()]);
  run.log("stopping");
});
