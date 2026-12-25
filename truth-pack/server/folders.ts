// The real server folders the pack's wider rounds were recorded on and are scored on: Minecraft of any
// version, a loader, and the mods or plugins of `stacks.json`, every file fetched from its publisher and
// checked by hash. Made once on a machine; none of it is in Git.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { jdk } from "../../tools/lib/fetch.ts";
import { offlineUuid } from "../../tools/bot/proto.ts";
import { CACHE, HERE, PACK } from "./pack.ts";

export type File = { url: string; hash: string; to?: string };
export type Loader = "vanilla" | "fabric" | "neoforge" | "forge" | "paper";
/** `installer` is the loader's own, or for Paper its jar. */
export type Stack = { mc: string; loader: Loader; server: File; installer?: File; loaderVersion?: string; files: File[] };
export const stacks = (): Record<string, Stack> => JSON.parse(readFileSync(join(HERE, "stacks.json"), "utf8"));

/** The Java Mojang ships a version with, as far as servers need to know it. */
export const javaFor = (mc: string) => { const [a, b, c = 0] = mc.split(".").map(Number); return jdk(a > 1 ? 25 : b >= 21 || (b === 20 && c >= 5) ? 21 : b >= 17 ? 17 : 8); };

const sum = (file: string, like: string) => createHash(({ 40: "sha1", 64: "sha256", 128: "sha512" } as Record<number, string>)[like.length]).update(readFileSync(file)).digest("hex");
function fetched(f: File): string {
  const to = join(CACHE, "files", f.hash.slice(0, 16), basename(f.to ?? decodeURIComponent(new URL(f.url).pathname)));
  if (existsSync(to)) return to;
  mkdirSync(dirname(to), { recursive: true });
  const part = `${to}.${process.pid}`;
  const r = spawnSync("curl", ["-fsSL", "--retry", "3", "-A", "mc-hyper/1.0 (https://github.com/Noisemaker111/mc-hyper)", "-o", part, f.url], { encoding: "utf8" });
  if (r.status !== 0) throw new Error(`${f.url}: ${r.stderr}`);
  if (sum(part, f.hash) !== f.hash) throw new Error(`${f.url} is not the file that was recorded`);
  renameSync(part, to);
  return to;
}

/** A stack's folder as its own installer leaves it, before a world or a player: shared, never run in. */
export function installed(stack: Stack): string {
  const dir = join(CACHE, "folders", createHash("sha1").update(JSON.stringify(stack)).digest("hex").slice(0, 16));
  if (existsSync(dir)) return dir;
  mkdirSync(dirname(dir), { recursive: true });
  const made = mkdtempSync(`${dir}-`);
  const run = (...args: string[]) => {
    const r = spawnSync(javaFor(stack.mc), args, { cwd: made, encoding: "utf8", maxBuffer: 1 << 28 });
    if (r.status !== 0) throw new Error(`${stack.loader} ${stack.mc} does not install:\n${(r.stdout + r.stderr).slice(-2000)}`);
  };
  cpSync(fetched(stack.server), join(made, "server.jar"));
  const installer = stack.installer && fetched(stack.installer);
  if (stack.loader === "fabric") run("-jar", installer!, "server", "-dir", made, "-mcversion", stack.mc, "-loader", stack.loaderVersion!);
  else if (stack.loader === "paper") {
    cpSync(installer!, join(made, "paper.jar"));
    mkdirSync(join(made, "cache"));
    cpSync(join(made, "server.jar"), join(made, `cache/mojang_${stack.mc}.jar`));
    run("-Dpaperclip.patchonly=true", "-jar", "paper.jar");
  } else if (stack.loader !== "vanilla") run("-jar", installer!, "--installServer", made);
  for (const f of stack.files) {
    const to = join(made, f.to!);
    mkdirSync(dirname(to), { recursive: true });
    cpSync(fetched(f), to);
  }
  try { renameSync(made, dir); } catch (e) { rmSync(made, { recursive: true }); if (!existsSync(dir)) throw e; }
  return dir;
}

/** A folder to run a server in: the stack's files by link, the world it starts from, its settings and the player as operator. */
export function folder(stack: Stack, dir: string, settings: Record<string, string | number | boolean>, player: string, world?: string) {
  const from = installed(stack);
  mkdirSync(dir, { recursive: true });
  for (const name of readdirSync(from)) {
    // Mods and plugins write beside themselves.
    if (name !== "mods" && name !== "plugins") { symlinkSync(join(from, name), join(dir, name)); continue; }
    mkdirSync(join(dir, name));
    for (const jar of readdirSync(join(from, name))) jar.endsWith(".jar") ? symlinkSync(join(from, name, jar), join(dir, name, jar)) : cpSync(join(from, name, jar), join(dir, name, jar), { recursive: true });
  }
  if (world) {
    const r = spawnSync("tar", ["-xJf", join(PACK, `${world}.tar.xz`), "-C", dir]);
    if (r.status !== 0) throw new Error(`the pack's ${world} does not unpack`);
  }
  writeFileSync(join(dir, "eula.txt"), "eula=true\n");
  writeFileSync(join(dir, "server.properties"), Object.entries(settings).map(([k, v]) => `${k}=${v}\n`).join(""));
  const uuid = offlineUuid(player).toString("hex").replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, "$1-$2-$3-$4-$5");
  writeFileSync(join(dir, "ops.json"), JSON.stringify([{ uuid, name: player, level: 4, bypassesPlayerLimit: false }]));
}
