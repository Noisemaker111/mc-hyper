// The pack's server folder and the run of one server in it, for the recorder (stock) and the scorer (ours).
import { spawn } from "node:child_process";
import { appendFileSync, copyFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { freePorts, installed, packs, RCON_PASSWORD, serverFolder } from "../../door-two/pack.ts";
import { resolvePack } from "../../tools/lib/pack.ts";
import { Rcon } from "./rcon.ts";

export async function folder(tag: string) {
  const pack = packs().find((p) => p.name === "atm10")!;
  await installed(pack);
  const ports = await freePorts(), dir = await serverFolder(pack, tag, ports, false);
  copyFileSync(join(await resolvePack(pack.from!), "user_jvm_args.txt"), join(dir, "user_jvm_args.txt"));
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
