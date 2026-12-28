// One release's proof: it makes a world, the world is converted, stock 1.21.1 loads the old one and the converted
// one, and what differs is listed. Keeps its worlds and `<release>.txt` under ~/.cache/mc-hyper/upgrade-proof.
//   bun blood-server/upgrade/prove.ts <release>                        converted by the same class on HotSpot
//   bun blood-server/upgrade/prove.ts <release> --server <mchyper bin>  converted and saved by the Blood server
// Run `build.ts` first. The server's way keeps only the chunks around the build, which hold everything placed.
import { spawn, spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";
import { javaFor } from "../../truth-pack/server/folders.ts";

const [release, how, server] = process.argv.slice(2);
const root = join(homedir(), ".cache/mc-hyper/upgrade-proof"), built = join(homedir(), ".cache/mc-hyper/upgrade-build");
const made = join(root, "made", release), work = join(root, how ? "server" : "hotspot", release);

/** A step in its own process, so that one that hangs or dies says which. */
function step(args: string[]) {
  const r = spawnSync(process.execPath, args, { encoding: "utf8", maxBuffer: 1 << 28, timeout: 240_000 });
  if (r.status !== 0) throw new Error(`${args.join(" ")}:\n${(r.stdout + r.stderr).slice(-3000)}`);
  return r.stdout;
}

/** Empties the region files' tables of every chunk away from the build. */
function trim(dir: string) {
  for (const name of readdirSync(dir, { recursive: true }) as string[]) {
    const at = /(?:^|\/)r\.(-?\d+)\.(-?\d+)\.mca$/.exec(name);
    if (!at) continue;
    const bytes = readFileSync(join(dir, name));
    if (bytes.length < 8192) continue;
    for (let i = 0; i < 1024; i++) {
      const x = Number(at[1]) * 32 + (i & 31), z = Number(at[2]) * 32 + (i >> 5);
      if (x < -4 || x > 5 || z < -4 || z > 5) bytes.writeUInt32BE(0, i * 4);
    }
    writeFileSync(join(dir, name), bytes);
  }
}

/** The Blood server opens the world, which converts it, and is stopped, which saves it. */
async function serve(dir: string) {
  const child = spawn(server, ["--world", "world", "--port", String(22000 + Math.floor(Math.random() * 3000))], { cwd: dir, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  child.stdout.on("data", (d) => (log += d));
  child.stderr.on("data", (d) => (log += d));
  let ended = false;
  const done = new Promise<void>((r) => child.on("exit", () => ((ended = true), r())));
  while (!/^READY/m.test(log) && !ended) await Bun.sleep(200);
  child.kill("SIGINT");
  await done;
  writeFileSync(join(dir, "server.log"), log);
  if (!/^READY.*world_read_only=false/m.test(log)) throw new Error(`the server did not open ${release} writable:\n${log.split("\n").filter((l) => /^(UPGRADE|mchyper|PACK_BLOCKER)/.test(l)).join("\n")}`);
}

if (!existsSync(join(made, "server.log"))) step([join(import.meta.dirname, "worlds.ts"), release, made]);
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const old = join(work, "old"), converted = join(work, "converted");
cpSync(join(made, "world"), old, { recursive: true });
rmSync(join(old, "session.lock"), { force: true });
if (how) trim(old);
cpSync(old, join(converted, "world"), { recursive: true });
const began = Date.now();
if (how) await serve(converted);
else {
  const jars = [...new Bun.Glob("x/META-INF/**/*.jar").scanSync(built)].map((f) => join(built, f));
  const r = spawnSync(javaFor("1.21.1"), ["-cp", [join(built, "upgrade.jar"), ...jars].join(delimiter), "mchyper.WorldUpgrade", join(converted, "world")], { cwd: work, encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`${release} does not convert:\n${(r.stdout + r.stderr).split("\n").filter((l) => /UPGRADE|Exception/.test(l)).join("\n").slice(-3000)}`);
}
const took = Math.round((Date.now() - began) / 1000);
const compare = join(import.meta.dirname, "compare.ts");
step([compare, "stock", old, join(work, "stock-old")]);
step([compare, "stock", join(converted, "world"), join(work, "stock-converted")]);
const report = step([compare, "diff", join(work, "stock-old/world"), join(work, "stock-converted/world")]);
writeFileSync(join(root, `${release}${how ? ".server" : ""}.txt`), report);
console.log(`${release}${how ? ` (server, converted in ${took}s)` : ""}: ${report.split("\n").find((l) => l.includes("are the same"))}`);
for (const d of ["stock-old", "stock-converted"]) rmSync(join(work, d), { recursive: true, force: true });
