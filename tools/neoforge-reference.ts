/** Prepare a disposable stock NeoForge 1.21.1 server for protocol capture. */
import { createHash } from "node:crypto";
import { mkdtempSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const runs = resolve(import.meta.dir, "../.runs");
mkdirSync(runs, { recursive: true });
const work = mkdtempSync(join(runs, "neoforge-"));
console.log(work);
const java = process.argv[2] ?? join(homedir(), "curseforge/minecraft/Install/java/Jre_21/bin/java.exe");
const version = "21.1.268";
const url = "https://maven.neoforged.net/releases/net/neoforged/neoforge/" + version + "/neoforge-" + version + "-installer.jar";
const response = await fetch(url);
if (!response.ok) throw new Error(String(response.status));
const bytes = await response.bytes();
if (createHash("sha256").update(bytes).digest("hex") !== "6e9da1f350ab34b303ebdec2d446389bd176632d84b61f7ba52eb5a80086c8ff")
  throw new Error("Unexpected NeoForge installer");
await Bun.write(join(work, "installer.jar"), bytes);
const result = Bun.spawnSync([java, "-jar", "installer.jar", "--installServer"], {
  cwd: work, stdout: "inherit", stderr: "inherit",
});
if (!result.success) process.exit(1);
const args = join(work, "libraries/net/neoforged/neoforge", version, "win_args.txt");
if (!await Bun.file(args).exists()) throw new Error("Missing NeoForge arguments");
console.log("Installed", args);
