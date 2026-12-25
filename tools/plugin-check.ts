#!/usr/bin/env bun
// Starts the built server on a real Paper 1.21.1 folder holding the published Vault.jar and runs its command over RCON.
// The expected lines are what Paper on HotSpot prints for the same folder.
// Run: bun tools/fetch-paper.ts once, then JAVA_HOME=<jdk 21> bun tools/plugin-check.ts [--server <mchyper-blood>]
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs, runProbe } from "./lib/client-probe.ts";
import { freePort, Rcon } from "./lib/server.ts";

const root = join(import.meta.dir, "..");
const paper = process.env.MC_PAPER_1211_DIR ?? join(homedir(), ".mmt/mc-hyper/paper/1.21.1");
const blood = existsSync(join(homedir(), ".blood/bin/blood")) ? join(homedir(), ".blood/bin/blood") : "blood";
const flag = process.argv.indexOf("--server");
let server = flag > 0 ? process.argv[flag + 1] : "";
if (!existsSync(join(paper, "plugins/Vault.jar"))) throw new Error(`no Paper folder at ${paper}: run bun tools/fetch-paper.ts`);

const work = mkdtempSync(join(tmpdir(), "plugin-check-"));
if (!server) {
  server = join(work, "mchyper-blood");
  const build = Bun.spawnSync([blood, "build", "--release", "-o", server], { cwd: join(root, "blood-server/app"), stdout: "inherit", stderr: "inherit" });
  if (build.exitCode !== 0) throw new Error(`blood build exited ${build.exitCode}`);
}
const dir = join(work, "server");
mkdirSync(join(dir, "plugins"), { recursive: true });
for (const name of ["libraries", "versions"]) symlinkSync(join(paper, name), join(dir, name), "junction");
copyFileSync(join(paper, "plugins/Vault.jar"), join(dir, "plugins/Vault.jar"));
writeFileSync(join(dir, "eula.txt"), "eula=true\n");
const port = await freePort();
writeFileSync(join(dir, "server.properties"),
  `server-port=${port}\nserver-ip=127.0.0.1\nonline-mode=false\nenable-rcon=true\nrcon.port=${port + 1}\nrcon.password=mchyper\n`);

const started = performance.now();
const child = Bun.spawn([server, "--pack", dir], { cwd: dir, stdout: "pipe", stderr: "pipe" });
let log = "";
const ready = Promise.withResolvers<void>();
const drain = async (stream: ReadableStream<Uint8Array>) => {
  for await (const chunk of stream) {
    log += new TextDecoder().decode(chunk);
    if (/^READY /m.test(log)) ready.resolve();
  }
};
const drained = Promise.all([drain(child.stdout), drain(child.stderr)]);
const limit = setTimeout(() => child.kill(9), 90_000);
try {
  await Promise.race([ready.promise, child.exited.then((code) => { throw new Error(`server exited ${code}`); })]);
  const readyS = ((performance.now() - started) / 1000).toFixed(1);
  const rcon = await Rcon.connect(port + 1, "mchyper");
  const said = await rcon.cmd("vault-info");
  const expected = ["[Vault] Vault v1.7.3-b131 Information", "[Vault] Economy: None [null]",
    "[Vault] Permission: SuperPerms [SuperPerms]", "[Vault] Chat: None [null]"];
  if (said !== expected.join("\n") && said !== expected.join("")) throw new Error(`vault-info said ${JSON.stringify(said)}`);
  if (!log.includes("[info/Vault] Enabled Version 1.7.3-b131")) throw new Error("Vault did not log that it enabled");
  const joined = await runProbe(parseArgs(["--host", "127.0.0.1", "--port", String(port), "--mode", "play",
    "--protocol", "767", "--cmd", "vault-info", "--timeout-ms", "30000"]));
  if (!joined.chat?.includes("do not have permission")) throw new Error(`a non-op player's vault-info said ${JSON.stringify(joined.chat)}`);
  await rcon.cmd("stop");
  rcon.close();
  const code = await child.exited;
  if (code !== 0) throw new Error(`server stopped with ${code}`);
  console.log(`ok: published Vault 1.7.3 enabled and answered vault-info like Paper, a joined non-op was refused (server ready in ${readyS} s)`);
} catch (error) {
  console.error(log.slice(-4000));
  throw error;
} finally {
  clearTimeout(limit);
  child.kill(9);
  await drained;
  rmSync(work, { recursive: true, force: true });
}
