// The packs door two is measured on, each installed once from its public download links and copied fresh for every run.
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { createServer } from "node:net";
import { harvestModsDir } from "../tools/bot/harvest.ts";
import { offlineUuid } from "../tools/bot/proto.ts";
import { download } from "../tools/lib/fetch.ts";
import { resolvePack } from "../tools/lib/pack.ts";
import { exec, linkTree } from "../tools/lib/proc.ts";
import { PLAYER, type Plan, type Seen } from "./session.ts";

export const HERE = import.meta.dir;
export const CACHE = join(homedir(), ".cache", "mc-hyper", "door-two");
export const RCON_PASSWORD = "door2";

/** `files`: every file a host downloads, by its place in the server folder. Or some or all mods of another pack. */
export type Pack = { name: string; loader: "fabric" | "neoforge"; files?: Record<string, { url: string; sha1: string }>; from?: string; mods?: string[] | "all" };
export const packs = (): Pack[] => readdirSync(join(HERE, "packs")).sort().map((f) => ({ name: f.slice(0, -5), ...JSON.parse(readFileSync(join(HERE, "packs", f), "utf8")) }));

/** What three real Java runs of the session showed, and what the player sent. */
export type Recorded = { at: string; plan: Plan; runs: Seen[]; saved: [string, string][]; javaCpuSeconds: number };
export const recordingOf = (pack: string) => join(HERE, "recordings", pack);

/** The pack as its host installs it: downloads only, nothing any server has run on. Validated by content stamp, not just name/eula. */
export async function installed(pack: Pack): Promise<string> {
  const dir = join(CACHE, "packs", pack.name);
  const stampFile = join(dir, ".pack-stamp");
  const from = pack.files ? undefined : await resolvePack(`pack:${pack.from}`.slice(5));
  const h = createHash("sha256").update(JSON.stringify(pack)).update("\0");
  if (from) {
    h.update(from).update("\0");
    const modsDir = join(from, "mods");
    if (existsSync(modsDir)) {
      const names = pack.mods === "all" ? readdirSync(modsDir).sort() : [...(pack.mods ?? [])].sort();
      for (const name of names) {
        const p = join(modsDir, name);
        h.update(name).update("\0").update(existsSync(p) ? String(statSync(p).size) : "missing").update("\0");
      }
    }
  }
  const stamp = h.digest("hex").slice(0, 20);
  if (existsSync(join(dir, "eula.txt")) && existsSync(stampFile) && readFileSync(stampFile, "utf8") === stamp) return dir;
  const part = `${dir}.${process.pid}`;
  rmSync(part, { recursive: true, force: true });
  mkdirSync(join(part, "mods"), { recursive: true });
  if (pack.files) {
    await Promise.all(Object.entries(pack.files).map(([to, f]) => download(f.url, join(part, to), { sha1: f.sha1 })));
    // The server launcher Fabric's site hands out is this manifest and the name of its main class.
    const libraries = Object.keys(pack.files).filter((f) => f.startsWith("libraries/"));
    const manifest = join(part, "manifest.txt");
    writeFileSync(manifest, `Main-Class: net.fabricmc.loader.impl.launch.server.FabricServerLauncher\nClass-Path: ${libraries.join("\n  ")}\n`);
    await exec(["python3", "-I", "-c", ZIP, manifest, join(part, "fabric-server-launch.jar")]);
    rmSync(manifest);
    writeFileSync(join(part, "fabric-server-launcher.properties"), "serverJar=server.jar\n");
  } else {
    linkTree(join(from!, "libraries"), join(part, "libraries"));
    const names = pack.mods === "all" ? readdirSync(join(from!, "mods")) : pack.mods!;
    const scratch = join(part, "all-mods");
    linkTree(join(from!, "mods"), scratch);
    for (const name of names) renameSync(join(scratch, name), join(part, "mods", name));
    rmSync(scratch, { recursive: true });
    if (pack.mods === "all") for (const d of ["config", "defaultconfigs", "kubejs", "datapacks", "local"]) if (existsSync(join(from!, d))) cpSync(join(from!, d), join(part, d), { recursive: true });
  }
  writeFileSync(join(part, "eula.txt"), "eula=true\n");
  writeFileSync(join(part, ".pack-stamp"), stamp);
  mkdirSync(dirname(dir), { recursive: true });
  rmSync(dir, { recursive: true, force: true });
  renameSync(part, dir);
  return dir;
}
const ZIP = `
import sys, zipfile
lines, out = open(sys.argv[1]).read().split("\\n"), "Manifest-Version: 1.0\\r\\n"
for line in "\\n".join(lines).replace("\\n  ", " ").strip().split("\\n"):
    while len(line) > 70: out, line = out + line[:70] + "\\r\\n", " " + line[70:]
    out += line + "\\r\\n"
with zipfile.ZipFile(sys.argv[2], "w") as z: z.writestr("META-INF/MANIFEST.MF", out + "\\r\\n"), z.writestr("fabric-server-launch.properties", "launch.mainClass=net.fabricmc.loader.impl.launch.knot.KnotServer\\n")
`;

/** Which of the script's mods the pack has. */
export function modIds(dir: string): Set<string> {
  const names = readdirSync(join(dir, "mods")).join("\n").toLowerCase();
  return new Set(["fabric-api", "waystones", "clumps", "letmedespawn", "ferritecore"].filter((id) => names.includes(id)));
}
export const channelNames = (dir: string) => harvestModsDir(join(dir, "mods"));

export type Ports = { game: number; rcon: number };
export const freePorts = async (): Promise<Ports> => {
  const held = [createServer(), createServer()];
  const [game, rcon] = await Promise.all(held.map((s) => new Promise<number>((done) => s.listen(0, "127.0.0.1", () => done((s.address() as { port: number }).port)))));
  await Promise.all(held.map((s) => new Promise((done) => s.close(done))));
  return { game, rcon };
};

/** A fresh server folder: the pack (or a folder it was made ready in), the recorded world and the player as operator. */
export async function serverFolder(pack: Pack, tag: string, ports: Ports, world: boolean, ready?: string): Promise<string> {
  const from = ready ?? await installed(pack), dir = join(CACHE, "runs", `${pack.name}-${tag}`);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const e of readdirSync(from)) {
    if (e === "libraries" || e === "mods" || e === ".fabric") linkTree(join(from, e), join(dir, e));
    else cpSync(join(from, e), join(dir, e), { recursive: true });
  }
  if (world) await exec(["tar", "-xJf", join(recordingOf(pack.name), "world.tar.xz"), "-C", dir]);
  const id = offlineUuid(PLAYER).toString("hex").replace(/(.{8})(.{4})(.{4})(.{4})(.{12})/, "$1-$2-$3-$4-$5");
  writeFileSync(join(dir, "ops.json"), JSON.stringify([{ uuid: id, name: PLAYER, level: 4, bypassesPlayerLimit: false }]));
  writeFileSync(join(dir, "server.properties"), Object.entries({
    "server-port": ports.game, "server-ip": "127.0.0.1", "online-mode": false, "enable-rcon": true, "rcon.port": ports.rcon, "rcon.password": RCON_PASSWORD,
    "level-seed": "door2", "view-distance": 4, "simulation-distance": 4, "spawn-protection": 0, "max-tick-time": -1, "sync-chunk-writes": false,
  }).map(([k, v]) => `${k}=${v}\n`).join(""));
  return dir;
}

/** How Java starts the pack: Fabric by its launcher jar, NeoForge by the arguments its installer wrote. */
export const javaArguments = (dir: string, pack: Pack) =>
  pack.loader === "fabric" ? ["-jar", "fabric-server-launch.jar", "nogui"] : [`@${new Bun.Glob("libraries/net/neoforged/neoforge/*/unix_args.txt").scanSync(dir).next().value}`, "nogui"];
