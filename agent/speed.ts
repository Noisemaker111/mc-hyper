// How much faster a recorded session's ticks are with the drop-in: plain Java and the drop-in replay it at the same time on the same machine, again and again.
//   bun agent/speed.ts run <session> [pairs]   plays the pairs, prints each, and writes build/speed/<session>-<id>.json
//   bun agent/speed.ts sum <folder>            the table over every such file under a folder
// The replaying and timing are agent/session.ts's own (`control`, `dropin`); this only pairs them. Each side has a checkout of its own, as the harness allows one
// run at a time in a checkout, and the two change places after every pair.
import { $ } from "bun";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, ".."), OUT = join(ROOT, "build", "speed"), ROWS = { tick: "server thread", process: "WHOLE PROCESS", start: "START, before joining", life: "launch to exit" };
type Side = Record<keyof typeof ROWS, number> & { ticks: number; differs: string[] };
type Pair = { session: string; plain: Side; dropin: Side };

async function play(cwd: string, side: "control" | "dropin", session: string, jar: string): Promise<Side> {
  const r = await $`${process.execPath} agent/session.ts ${side} ${session}`.cwd(cwd).env({ ...process.env, MCHYPER_JAR: jar }).quiet().nothrow(), text = r.stdout.toString();
  const row = (name: string) => { const m = text.match(new RegExp(`^${name}\\s+(?:(\\d+) t\\s+)?([\\d.]+)\\s`, "m")); if (!m) throw new Error(`${side} ${session} did not finish\n${(text + r.stderr).slice(-3000)}`); return m; };
  return { ...Object.fromEntries(Object.entries(ROWS).map(([k, name]) => [k, +row(name)[2]])) as Record<keyof typeof ROWS, number>, ticks: +row(ROWS.tick)[1], differs: text.slice(0, text.indexOf("CPU ms")).trim().split("\n").filter((l) => !/ calls$|repeats the recording/.test(l)) };
}

const line = (what: string, all: Pair[], of: (s: Side) => number, unit: string) => {
  const ratios = all.map((p) => of(p.plain) / of(p.dropin)).sort((a, b) => a - b), mean = (side: "plain" | "dropin") => all.reduce((n, p) => n + of(p[side]), 0) / all.length;
  return `${what.padEnd(26)} ${mean("plain").toFixed(2).padStart(10)} ${mean("dropin").toFixed(2).padStart(10)} ${unit.padEnd(4)} ${Math.exp(ratios.reduce((n, r) => n + Math.log(r), 0) / ratios.length).toFixed(2).padStart(6)}x   ${ratios[0].toFixed(2)} to ${ratios.at(-1)!.toFixed(2)} over ${all.length}`;
};

const [cmd, what, pairs = "2"] = process.argv.slice(2);
if (cmd === "run" && what) {
  const other = join(ROOT, "build", "speed-checkout"), jar = resolve(process.env.MCHYPER_JAR ?? join(ROOT, "build", "mc-hyper.jar")), got: Pair[] = [];
  if (!process.env.MCHYPER_JAR) await $`${process.execPath} agent/build.ts build`.cwd(ROOT).quiet();
  await $`rm -rf ${other} && git clone -q --shared ${ROOT} ${other}`;
  if (existsSync(join(ROOT, "node_modules"))) await $`ln -s ${join(ROOT, "node_modules")} ${join(other, "node_modules")}`;
  mkdirSync(OUT, { recursive: true });
  for (let i = 0; i < +pairs; i++) {
    const [a, b] = i % 2 ? [ROOT, other] : [other, ROOT];
    const [plain, dropin] = await Promise.all([play(a, "control", what, jar), play(b, "dropin", what, jar)]);
    got.push({ session: what, plain, dropin });
    console.log(line(`${what}, pair ${i + 1}: a tick`, got.slice(-1), (s) => s.tick / s.ticks, "ms"), "\n  plain:", plain.differs.join("; ") || "as recorded", "\n  drop-in:", dropin.differs.join("; ") || "as recorded");
  }
  writeFileSync(join(OUT, `${what}-${Date.now()}.json`), JSON.stringify(got));
} else if (cmd === "sum" && what) {
  const all = [...new Bun.Glob("**/*.json").scanSync({ cwd: what, absolute: true })].flatMap((f) => JSON.parse(readFileSync(f, "utf8")) as Pair[]);
  if (!all.length) throw new Error(`no pairs under ${what}`);
  console.log(`CPU time, both sides at once    plain    drop-in      speed-up   lowest and highest pair`);
  for (const [name, p] of Map.groupBy(all, (x) => x.session)) {
    console.log(line(`${name}: a tick`, p, (s) => s.tick / s.ticks, "ms"));
    console.log(line("  whole process", p, (s) => s.process / 1000, "s"));
    console.log(line("  start-up", p, (s) => s.start / 1000, "s"));
    const odd = [...new Set(p.flatMap((x) => x.dropin.differs.filter((d) => !x.plain.differs.includes(d))))];
    if (odd.length) console.log(`  only the drop-in differs from the recording: ${odd.slice(0, 4).join("; ")}`);
  }
} else throw new Error("bun agent/speed.ts run <session> [pairs] | sum <folder>");
