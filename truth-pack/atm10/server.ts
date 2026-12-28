// The pack's server folder and the run of one server in it, for the recorder (stock) and the scorer (ours).
import { spawn } from "node:child_process";
import { appendFileSync, copyFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { freePorts, installed, packs, RCON_PASSWORD, serverFolder } from "../../door-two/pack.ts";
import { resolvePack } from "../../tools/lib/pack.ts";
import { withRequired } from "../../tools/lib/mods.ts";
import { Rcon } from "./rcon.ts";
import { ask, FEW, Stopped, type Family } from "./questions.ts";

export async function folder(tag: string) {
  let pack = packs().find((p) => p.name === "atm10")!;
  if (FEW) pack = { ...pack, name: `atm10-${FEW.join("+")}`, mods: withRequired(join(await resolvePack(pack.from!), "mods"), FEW) };
  await installed(pack);
  const ports = await freePorts(), dir = await serverFolder(pack, tag, ports, false);
  // The heap the pack's host gives it; a few of its mods need no more than a small machine has.
  if (FEW) writeFileSync(join(dir, "user_jvm_args.txt"), "-Xmx3G\n");
  else copyFileSync(join(await resolvePack(pack.from!), "user_jvm_args.txt"), join(dir, "user_jvm_args.txt"));
  appendFileSync(join(dir, "server.properties"), "level-type=minecraft\\:flat\ngenerate-structures=false\nspawn-monsters=false\n");
  return { dir, ports };
}

/** Starts a server, keeps its log in `log`, and waits until it answers RCON. */
export async function start(command: string[], dir: string, port: number, log: string, minutes: number, env: NodeJS.ProcessEnv = process.env) {
  writeFileSync(log, "");
  const child = spawn(command[0]!, command.slice(1), { cwd: dir, env });
  let ended: string | undefined;
  child.on("exit", (code, signal) => (ended = signal ?? `status ${code}`));
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (d: Buffer) => appendFileSync(log, d));
  const from = Date.now();
  let rcon: Rcon | undefined;
  for (let next = 120_000; !rcon; await Bun.sleep(2000)) {
    if (ended) throw new Error(`the server stopped (${ended}) before it answered`);
    if (Date.now() - from > minutes * 60_000) throw (child.kill("SIGKILL"), new Error(`no answer after ${minutes} min`));
    if (Date.now() - from > next) (next += 120_000), console.log(`still starting after ${((Date.now() - from) / 60_000).toFixed(0)} min`);
    rcon = await Rcon.open(port, RCON_PASSWORD).catch(() => undefined);
  }
  console.log(`the server answers after ${((Date.now() - from) / 1000).toFixed(0)} s`);
  const stop = async () => {
    rcon!.close();
    child.kill("SIGTERM");
    for (let i = 0; i < 600 && !ended; i++) await Bun.sleep(1000);
    if (!ended) child.kill("SIGKILL");
  };
  return { rcon, stop, ended: () => ended };
}

type Running = Awaited<ReturnType<typeof start>>;

/**
 * One asking of every question, over as many servers as it takes. When a server stops answering, what stood on the stage
 * is asked one thing at a time on the next one, and a thing that was alone there is left unanswered and named in `stops`.
 * It gives up after `until`, so that what there is can still be written down.
 */
export function asker(boot: () => Promise<Running>, until: number) {
  let running: Running | undefined, restarts = 0;
  const stops: string[] = [], killers = new Set<string>(), alone = new Set<string>();
  return {
    stops,
    async ask(all: Family[], shift: number, answers: Map<string, string[]>, log: (line: string) => void) {
      while (Date.now() < until && restarts <= 60) {
        running ??= await boot();
        try {
          await ask(running.rcon, all, shift, (thing, said) => void answers.set(thing, said), log, new Set([...answers.keys(), ...killers]), alone);
          return;
        } catch (e) {
          if (!(e instanceof Stopped)) throw e;
          const why = `${e.stage.length === 1 ? e.stage[0] : `one of ${e.stage.length} from ${e.stage[0]}`}: ${e.message}${running.ended() ? ` (${running.ended()})` : ""}`;
          log(`THE SERVER STOPPED ANSWERING after ${answers.size} things, at ${why}`);
          if (e.stage.length === 1) killers.add(e.stage[0]!), stops.push(why);
          else for (const thing of e.stage) alone.add(thing);
          if (!e.stage.length) stops.push(why);
          await running.stop();
          running = undefined, restarts++;
        }
      }
    },
    stop: async () => running?.stop(),
  };
}
