#!/usr/bin/env bun
// Starts the built server on a real Paper 1.21.1 folder holding the published Vault and Simple Welcome Message jars,
// runs Vault's command over RCON and joins a player. The expected lines are what Paper on HotSpot prints.
// Run: bun tools/fetch-paper.ts once, then JAVA_HOME=<jdk 21> bun tools/plugin-check.ts [--server <mchyper-blood>]
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { readFileSync } from "node:fs";
import { sourceHash } from "../blood-server/bukkit-host/sources.ts";
import { parseArgs, runProbe } from "./lib/client-probe.ts";
import { linkTree } from "./lib/proc.ts";
import { freePort, Rcon } from "./lib/server.ts";

const root = join(import.meta.dir, "..");
const paper = process.env.MC_PAPER_1211_DIR ?? join(homedir(), ".mmt/mc-hyper/paper/1.21.1");
const blood = existsSync(join(homedir(), ".blood/bin/blood")) ? join(homedir(), ".blood/bin/blood") : "blood";
const flag = process.argv.indexOf("--server");
let server = flag > 0 ? process.argv[flag + 1] : "";
if (!existsSync(join(paper, "plugins/WelcomeMessage.jar"))) throw new Error(`no Paper folder at ${paper}: run bun tools/fetch-paper.ts`);

// The server embeds the compiled host: Java edited without `generate.ts` would be tested against old classes.
if (!readFileSync(join(root, "blood-server/mc-proto/bukkit_host_classes.blood"), "utf8").includes(`/// sources ${sourceHash()}\n`)) {
  throw new Error("the embedded host classes are behind their sources: run bun blood-server/bukkit-host/generate.ts");
}
const work = mkdtempSync(join(tmpdir(), "plugin-check-"));
if (!server) {
  server = join(work, "mchyper-blood");
  const build = Bun.spawnSync([blood, "build", "--release", "-o", server], { cwd: join(root, "blood-server/app"), stdout: "inherit", stderr: "inherit" });
  if (build.exitCode !== 0) throw new Error(`blood build exited ${build.exitCode}`);
}
const dir = join(work, "server");
mkdirSync(join(dir, "plugins"), { recursive: true });
for (const name of ["libraries", "versions"]) linkTree(join(paper, name), join(dir, name));
for (const jar of ["Vault.jar", "WelcomeMessage.jar"]) copyFileSync(join(paper, "plugins", jar), join(dir, "plugins", jar));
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
  // Not a plugin.yml command: Bukkit's own, found in the command map the way runtime-registered ones are.
  const about = await rcon.cmd("version Vault");
  if (!about.includes("1.7.3-b131") || !about.includes("Vault is a Permissions")) throw new Error(`version Vault said ${JSON.stringify(about)}`);
  // Two commands: the welcome can arrive while the first one's reply is awaited.
  const joined = await runProbe(parseArgs(["--host", "127.0.0.1", "--port", String(port), "--mode", "play",
    "--protocol", "767", "--cmd", "vault-info", "--cmd", "effect give @s speed", "--cmd", "vault-info", "--timeout-ms", "30000"]));
  const chat = (joined.systemChat ?? []).join("\n");
  if (!chat.includes("Welcome to the server ")) throw new Error(`the join event sent no welcome: ${JSON.stringify(chat)}`);
  if (!chat.includes("do not have permission")) throw new Error(`a non-op player's vault-info said ${JSON.stringify(chat)}`);
  if (/Applied effect/i.test(chat)) throw new Error(`a non-op player ran the server's /effect: ${JSON.stringify(chat)}`);
  // The tick after the player leaves delivers the quit event.
  for (let i = 0; i < 200 && !(await rcon.cmd("list")).startsWith("There are 0"); i++);
  await rcon.cmd("list");
  await rcon.cmd("stop");
  rcon.close();
  const code = await child.exited;
  if (code !== 0) throw new Error(`server stopped with ${code}`);
  if (!log.includes("[info/Vault] Disabling Vault v1.7.3-b131")) throw new Error("Vault was not disabled at stop");
  const failed = log.split("\n").find((line) => /plugin (join|quit) event for .* failed|Could not pass event|disabling plugins failed/.test(line));
  if (failed) throw new Error(failed);
  console.log(`ok: published Vault 1.7.3 enabled and answered vault-info like Paper, a joined non-op got Welcome Message's greeting and was refused it and /effect (server ready in ${readyS} s)`);
} catch (error) {
  console.error(log.slice(-4000));
  throw error;
} finally {
  clearTimeout(limit);
  child.kill(9);
  await drained;
  rmSync(work, { recursive: true, force: true });
}
