// Starts one of the truth pack's modded servers with the server its quick check built last, and prints the whole log: the
// scorer says only the last line of a server that stopped.
//   bun door-two/start.ts <stack> [seconds]     a stack of truth-pack/server/stacks.json, e.g. fabric-1.21.1
//   bun door-two/start.ts --fetch               only fetches and installs every modded stack, one after another
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { folder, installed, javaFor, stacks } from "../truth-pack/server/folders.ts";
import { CACHE, recordedWide } from "../truth-pack/server/pack.ts";
import { settings, WIDE } from "../truth-pack/server/wide.ts";

const [name, seconds = "150"] = process.argv.slice(2), all = stacks();
if (name === "--fetch") {
  // The scorer's rounds install side by side, and on a machine with nothing yet they fetch the same file into one place.
  for (const r of recordedWide()) if (WIDE[r].family === "mods") installed(all[WIDE[r].stack]);
  process.exit(0);
}
if (!all[name]) throw new Error(`no stack ${name}; there are: ${Object.keys(all).join(" ")}`);
const quick = join(CACHE, "quick"), built = readdirSync(quick).flatMap((d) => readdirSync(join(quick, d)).filter((f) => /^[0-9a-f]{16}$/.test(f)).map((f) => join(quick, d, f))).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
if (!built) throw new Error("no server yet: bun truth-pack/server/score.ts --door-two <round> builds it");
const own = mkdtempSync(join(tmpdir(), "start-")), dir = join(own, "server");
folder(all[name], dir, settings(767, "mods"), "StockBot", `world-${name}`);
const r = spawnSync(built, ["--pack", dir, "--host", "127.0.0.1", "--port", "0", "--write-world", "--aot-cache", join(own, "compiled")],
  { cwd: dir, env: { ...process.env, JAVA_HOME: dirname(dirname(javaFor(all[name].mc))) }, stdio: "inherit", timeout: Number(seconds) * 1000, killSignal: "SIGKILL" });
console.log(r.signal ? `stopped by hand after ${seconds} s` : `it ended by itself with ${r.status}`);
rmSync(own, { recursive: true, force: true });
