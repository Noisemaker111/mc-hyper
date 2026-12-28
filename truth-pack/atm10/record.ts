// The recorder: starts stock NeoForge on the whole pack with Asker.java beside it, keeps the list of what the mods
// registered, and asks stock every question twice. An answer the two askings differ in is chance and is not asked for.
//   bun truth-pack/atm10/record.ts        # needs some 12 GB; writes truth-pack/atm10/recorded/
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { gzipSync } from "node:zlib";
import { jdk, ROOT } from "../../tools/lib/fetch.ts";
import { families, readList, RECORDED } from "./questions.ts";
import { asker, folder, start } from "./server.ts";

const work = join(ROOT, ".runs", "atm10-record"), classes = join(work, "classes");
mkdirSync(classes, { recursive: true });
mkdirSync(RECORDED, { recursive: true });
const { dir, ports } = await folder("stock");
{
  const source = join(import.meta.dir, "ask"), jars = [...new Bun.Glob("libraries/**/*.jar").scanSync({ cwd: dir, absolute: true })];
  const must = (args: string[]) => { if (spawnSync(args[0]!, args.slice(1), { stdio: "inherit" }).status !== 0) throw new Error(`${args[0]} failed`); };
  writeFileSync(join(work, "javac.args"), `-nowarn -proc:none -d ${classes} -cp ${jars.join(delimiter)} ${join(source, "Asker.java")}\n`);
  must([join(dirname(jdk(21)), "javac"), `@${join(work, "javac.args")}`]);
  must([join(dirname(jdk(21)), "jar"), "cf", join(dir, "mods", "mhask.jar"), "-C", classes, ".", "-C", source, "META-INF"]);
}
const unix = new Bun.Glob("libraries/net/neoforged/neoforge/*/unix_args.txt").scanSync(dir).next().value!;
const boot = async () => {
  rmSync(join(dir, "world"), { recursive: true, force: true });
  rmSync(join(dir, "mhask.tsv"), { force: true });
  const server = await start([jdk(21), "@user_jvm_args.txt", `@${unix}`, "nogui"], dir, ports.rcon, join(work, "server.log"), 60);
  // RCON opens before the server has started; Asker writes when it has.
  for (let i = 0; !existsSync(join(dir, "mhask.tsv")); i++, await Bun.sleep(1000)) {
    if (server.ended() || i > 900) throw (await server.stop(), new Error(`stock wrote no list:\n${readFileSync(join(work, "server.log"), "utf8").split("\n").filter((l) => /mhask|Exception|ERROR/.test(l)).slice(-60).join("\n")}`));
  }
  await Bun.sleep(5000);
  return server;
};
const first = await boot();
let booted: typeof first | undefined = first;
// The job has some time left after this, for writing and keeping what there is.
const asking = asker(async () => { const s = booted ?? await boot(); booted = undefined; return s; }, Date.now() + 140 * 60_000);
const text = readFileSync(join(dir, "mhask.tsv"), "utf8"), list = readList(text);
writeFileSync(join(RECORDED, "list.tsv.gz"), gzipSync(text.split("\n").filter(Boolean).sort().join("\n") + "\n", { level: 9 }));
const counts = new Map<string, number>();
for (const t of list) counts.set(t.kind, (counts.get(t.kind) ?? 0) + 1);
console.log(`the mods registered ${list.length} things: ${[...counts].map(([k, n]) => `${n} ${k}`).join(", ")}`);

const takes: Map<string, string[]>[] = [new Map(), new Map()];
/** What there is so far, so that a run cut short still leaves its answers. */
const keep = () => {
  const lines = [...takes[0]!].map(([thing, first]) => {
    const second = takes[1]!.get(thing);
    return `${thing}\t${JSON.stringify(first.map((a, i) => (second && second[i] !== a ? null : a)))}`;
  });
  writeFileSync(join(RECORDED, "said.tsv.gz"), gzipSync(lines.sort().join("\n") + "\n", { level: 9 }));
};
try {
  for (const family of families(list)) for (const [take, shift] of [0, 2].entries()) {
    await asking.ask([family], shift, takes[take]!, (l) => console.log(`take ${take + 1} ${l}`));
    keep();
  }
} finally {
  keep();
  await asking.stop();
}
if (asking.stops.length) console.log(`things that took stock down:\n${asking.stops.join("\n")}`);
