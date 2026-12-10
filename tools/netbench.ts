// Runs native/mchyper-net's netbench (epoll per packet vs epoll batched vs raw io_uring on Minecraft-shaped loopback
// traffic) in a cgroup scope and writes its JSON lines to results/<stamp>-netbench-<label>.jsonl.
// Usage: bun tools/netbench.ts --label heavy -- --players 80 --packets 600 --size 12 --ticks 200 --repeat 3
import { $ } from "bun";
import { join } from "node:path";
import { writeFileSync, mkdirSync } from "node:fs";
import { ROOT } from "./lib/fetch.ts";
import { waitForQuietBox, releaseBox } from "./lib/launch.ts";
const argv = process.argv.slice(2);
const sep = argv.indexOf("--");
const label = argv[argv.indexOf("--label") + 1] ?? "run";
const passthru = sep >= 0 ? argv.slice(sep + 1) : [];
await $`cargo build --release -q -p mchyper-net --bin netbench`.cwd(ROOT);
await waitForQuietBox((m) => console.error(`[netbench] ${m}`));
const unit = `mchyper-netbench-${Date.now().toString(36)}`;
const out = await $`systemd-run --user --scope --quiet --unit=${unit} -p CPUQuota=200% -p MemoryMax=2G ${join(ROOT, "target/release/netbench")} ${passthru}`.text();
releaseBox();
const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
mkdirSync(join(ROOT, "results"), { recursive: true });
const file = join(ROOT, "results", `${stamp}-netbench-${label}.jsonl`);
const host = { type: "netbench-run", label, args: passthru, kernel: (await $`uname -r`.text()).trim(), cpu: "Xeon E3-1270 v6 4c/8t" };
writeFileSync(file, [JSON.stringify(host), ...out.trim().split("\n")].join("\n") + "\n");
console.log(out.trim());
console.error(`[netbench] wrote ${file}`);
