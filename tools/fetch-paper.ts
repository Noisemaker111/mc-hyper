// Installs the real Paper 1.21.1 server folder the plugin host is built and tested against, with
// the published Vault and Simple Welcome Message plugins in plugins/. Nothing is checked into Git. Run: bun tools/fetch-paper.ts
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const dir = process.env.MC_PAPER_1211_DIR ?? join(homedir(), ".mmt/mc-hyper/paper/1.21.1");
const headers = { "User-Agent": "server-fetch/1.0" };

async function get(url: string, to: string, sha256: string) {
  if (!existsSync(to)) {
    const res = await fetch(url, { headers });
    if (!res.ok) throw new Error(`${url}: ${res.status}`);
    writeFileSync(to, new Uint8Array(await res.arrayBuffer()));
  }
  const found = createHash("sha256").update(readFileSync(to)).digest("hex");
  if (found !== sha256) throw new Error(`${to}: sha256 ${found}, expected ${sha256}`);
}

mkdirSync(join(dir, "plugins"), { recursive: true });
// Build 133 is the one the host classes are compiled against.
const res = await fetch("https://fill.papermc.io/v3/projects/paper/versions/1.21.1/builds/133", { headers });
if (!res.ok) throw new Error(`paper build 133: ${res.status}`);
const jar = ((await res.json()) as any).downloads["server:default"];
await get(jar.url, join(dir, "paper.jar"), jar.checksums.sha256);
const java = process.env.JAVA_HOME ? join(process.env.JAVA_HOME, "bin/java") : "java";
const unpack = Bun.spawnSync([java, "-Dpaperclip.patchonly=true", "-jar", "paper.jar"], { cwd: dir, stdout: "inherit", stderr: "inherit" });
if (unpack.exitCode !== 0) throw new Error(`paperclip exited ${unpack.exitCode}`);
await get("https://github.com/MilkBowl/Vault/releases/download/1.7.3/Vault.jar", join(dir, "plugins/Vault.jar"),
  "a6b5ed97f43a5cf5bbaf00a7c8cd23c5afc9bd003f849875af8b36e6cf77d01d");
await get("https://cdn.modrinth.com/data/rGE6Kmx6/versions/nT8NKyfu/WelcomeMessage-1.0.jar", join(dir, "plugins/WelcomeMessage.jar"),
  "9557626f24b7a3dc159672fb1c124b204fd909905716a9df747e737e4b4618c0");
// Paper's API is annotated with these but ships without them, and a JDK newer than 21 will not compile against it so.
await get("https://repo1.maven.org/maven2/org/jetbrains/annotations/26.0.2/annotations-26.0.2.jar", join(dir, "cache/annotations.jar"),
  "2037be378980d3ba9333e97955f3b2cde392aa124d04ca73ce2eee6657199297");
console.log(`Paper 1.21.1 with Vault and Simple Welcome Message: ${dir}`);
