// Runs native/mchyper-net's netbench (epoll per packet vs epoll batched vs raw io_uring on Minecraft-shaped loopback
// traffic) as a child of the run (a capped scope with systemd, a process group without) and writes its JSON lines to
// results/<stamp>-netbench-<label>.jsonl with the machine it ran on. Built with the cargo profile tools/manifest.toml
// pins for this workspace.
// Usage: bun tools/netbench.ts --label heavy [--no-wait] -- --players 80 --packets 600 --size 12 --ticks 200 --repeat 3
import { join } from "node:path";
import { writeFileSync, mkdirSync } from "node:fs";
import { ROOT, RESULTS, machine, ioUring } from "./lib/machine.ts";
import { cargoProfile } from "./lib/manifest.ts";
import { exec } from "./lib/proc.ts";
import { main } from "./lib/run.ts";

const argv = process.argv.slice(2);
const sep = argv.indexOf("--");
const own = sep >= 0 ? argv.slice(0, sep) : argv;
const label = own.includes("--label") ? own[own.indexOf("--label") + 1] : "run";
const noWait = own.includes("--no-wait");
const passthru = sep >= 0 ? argv.slice(sep + 1) : [];
const profile = cargoProfile("mchyper");

const backends = passthru.includes("--backends") ? passthru[passthru.indexOf("--backends") + 1].split(",") : ["epoll-packet", "epoll-batch", "uring"];

await main("netbench", {
  cargo: true, diskGb: 1,
  check: () => {
    if (!backends.includes("uring")) return [];
    const u = ioUring();
    return u.ok ? [] : [`io_uring is not available to this process: ${u.why}; or measure only epoll with -- --backends epoll-packet,epoll-batch`];
  },
}, async (run) => {
  run.log(`cargo build --profile ${profile} -p mchyper-net --bin netbench`);
  await exec(["cargo", "build", "--profile", profile, "-q", "-p", "mchyper-net", "--bin", "netbench"], { cwd: ROOT });
  await run.lease({ wait: !noWait, slot: false }); // native loops only, no game JVM
  const out: string[] = [];
  const child = run.spawn("netbench", [join(ROOT, "target", profile, "netbench"), ...passthru], { cwd: ROOT, cpuQuotaPct: 200, memoryMaxMb: 2048 });
  child.onLine = (l) => { if (l.startsWith("{")) out.push(l); };
  const e = await child.exited;
  if (e.code !== 0) throw new Error(`netbench failed: ${child.describeExit()}`);
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
  mkdirSync(RESULTS, { recursive: true });
  const file = join(RESULTS, `${stamp}-netbench-${label}.jsonl`);
  const m = machine();
  const host = { type: "netbench-run", label, args: passthru, profile, kernel: m.kernel, cpu: m.cpu, cores: m.cores, machine: m.id, container: m.container, job: m.job, log: run.logPath };
  writeFileSync(file, [JSON.stringify(host), ...out].join("\n") + "\n");
  console.log(out.join("\n"));
  run.log(`wrote ${file}`);
});
