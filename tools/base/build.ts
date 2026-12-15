// Builds the lived-in base (tools/base/plan.ts) into a running server with console commands, in batches (the way
// chunks.ts types its checks: one write, run in one tick, answers in the log), and proves each part works.
import type { Server } from "../lib/server.ts";
import { RunFailure } from "../lib/run.ts";
import { forceloadCmds, waitLoaded } from "../lib/world.ts";
import { idsIn, missingIds } from "./ids.ts";
import { FITS, type BasePlan } from "./plan.ts";

let batchNo = 0;
// what a command that did nothing prints (fill of air over air, "No blocks were filled", is not a failure)
const FAIL = /Unknown or incomplete command|<--\[HERE\]|Could not set the block|That position is not loaded|Unable to summon|Too many blocks|Unknown block type|Unknown item|Invalid |Expected |Incorrect argument|does not have property|not a block entity/;

/** Types every line on the server console in one write and waits until the server has run them all (a `say` marker
 * after the last line comes back in the log). `onLine` sees every log line before the marker. Fails when the server
 * exits, or is idle and silent for stallS while the marker has not come back. */
async function typed(s: Server, lines: string[], onLine: (line: string) => void, stallS = 180) {
  const marker = `mchyper-batch-${process.pid}-${++batchNo}`;
  let done!: () => void;
  const seen = new Promise<void>((r) => { done = r; });
  const prev = s.onLine;
  s.onLine = (line) => { prev?.(line); if (line.includes(marker)) done(); else onLine(line); };
  try {
    s.console([...lines, `say ${marker}`]);
    let idle = 0, lastCpu = s.child!.cpuUs(), lastOut = s.child!.outputCount;
    for (;;) {
      const r = await Promise.race([seen.then(() => "seen"), s.child!.died(), Bun.sleep(1000).then(() => "tick")]); // watch-run: ok (the marker line is the event; the tick samples progress)
      if (r === "seen") return;
      const cpu = s.child!.cpuUs(), out = s.child!.outputCount;
      idle = cpu - lastCpu > 50_000 || out !== lastOut ? 0 : idle + 1;
      lastCpu = cpu; lastOut = out;
      if (idle >= stallS) throw new RunFailure(`the server stopped working through a ${lines.length}-line console batch: idle and silent for ${stallS} s`);
    }
  } finally { s.onLine = prev; }
}

/** Runs a batch of commands; returns the log lines that say a command failed. */
export async function typeBatch(s: Server, lines: string[]): Promise<string[]> {
  const errors: string[] = [];
  await typed(s, lines, (l) => { if (FAIL.test(l)) errors.push(l.replace(/^.*?\]: /, "")); });
  return errors;
}

/** `execute if ...` checks typed in one batch: one boolean per check, in order. */
export async function checkBatch(s: Server, checks: string[]): Promise<boolean[]> {
  const out: boolean[] = [];
  for (let i = 0; i < checks.length; i += 4000) {
    const part = checks.slice(i, i + 4000);
    const got: boolean[] = [];
    await typed(s, part, (l) => { const m = l.match(/Test (passed|failed)/); if (m) got.push(m[1] === "passed"); });
    if (got.length !== part.length) throw new RunFailure(`${part.length} checks typed, ${got.length} answered (a check is not an execute if/unless command?)`);
    out.push(...got);
  }
  return out;
}

/** Fails, listing them, when the server's jars lack a block or item the plan uses. */
export function checkIds(plan: BasePlan, modsDir: string) {
  const missing = missingIds(plan.ids, idsIn(modsDir));
  if (missing.length) throw new Error(`the lived-in base needs ${missing.join(", ")}, which no jar in ${modsDir} defines (this server lacks the mod, or the mod renamed it); pick a pack that has them or set that part's size to 0 (--base pipes=0,...)`);
}

export interface BaseProof {
  pipes: { planned: number; present: number; connected: number; extractors: number; destinationsFed: number; destinations: number };
  drawers: { planned: number; present: number; linked: number; fitDrawersFed: number; importedFromBarrel: boolean };
  entities: { mobs: number; items: number; planned: { mobs: number; items: number } };
  buildS: number; settleS: number;
}

/** Builds the plan into the server (force-loading its chunks for good), lets it run settleS, and proves each part works:
 * every pipe present with its planned connections, items reached destination barrels, every drawer linked to the
 * controller, the AE2 import bus moved the barrel's fitting item through the storage bus into the drawers, and the
 * summoned entities are there. A part that fails its proof fails the build. */
export async function buildBase(s: Server, plan: BasePlan, log: (m: string) => void, settleS = 30): Promise<BaseProof> {
  const rcon = s.rcon!;
  for (const c of forceloadCmds(plan.chunks, "add")) await rcon.cmd(c);
  await waitLoaded(s, plan.chunks, log);
  const t0 = Date.now();
  for (const st of plan.steps) {
    const t = Date.now();
    const errors = await typeBatch(s, st.lines);
    log(`  base ${st.name}: ${st.lines.length} commands in ${((Date.now() - t) / 1000).toFixed(1)} s${errors.length ? `, ${errors.length} failed` : ""}`);
    if (errors.length) throw new RunFailure(`base step "${st.name}" failed ${errors.length} commands, first: ${errors.slice(0, 3).join(" | ")}`);
  }
  const g = plan.geo;
  const buildS = (Date.now() - t0) / 1000;
  log(`  base built in ${buildS.toFixed(0)} s; running it ${settleS} s before the proof`);
  await Promise.race([Bun.sleep(settleS * 1000), s.child!.died()]); // watch-run: ok (the base has to run for items to move; nothing signals it)

  const n = (bs: boolean[]) => bs.filter(Boolean).length;
  const at = (p: { x: number; y: number; z: number }) => `${p.x} ${p.y} ${p.z}`;
  const present = await checkBatch(s, g.pipes.map((p) => `execute if block ${at(p.pos)} pipez:item_pipe`));
  const connected = await checkBatch(s, g.pipes.map((p) => `execute if block ${at(p.pos)} pipez:item_pipe${p.state ? `[${p.state}]` : ""}`));
  const fed = await checkBatch(s, g.destinations.map((p) => `execute if data block ${at(p)} Items[24]`)); // a 25th stack: a free slot got items
  const drawersPresent = await checkBatch(s, g.drawers.map((p) => `execute if block ${at(p)} functionalstorage:oak_1`));
  const fitFed = await checkBatch(s, g.fitDrawers.map((p) => `execute unless data block ${at(p)} handler.BigItems.0{Amount:1000}`));
  const [stillInBarrel] = plan.spec.drawers > 0 ? await checkBatch(s, [`execute if data block ${at(g.ae2Source)} Items[{id:"${FITS}"}]`]) : [true];
  await rcon.cmd("scoreboard objectives add mhb_proof dummy");
  const score = async (cmd: string) => { await rcon.cmd(`execute store result score #n mhb_proof run ${cmd}`); return Number((await rcon.cmd("scoreboard players get #n mhb_proof")).match(/has (-?\d+)/)?.[1] ?? NaN); };
  const linked = plan.spec.drawers > 0 ? await score(`data get block ${at(g.controller)} connectedDrawers`) : 0;
  const items = await score(`execute if entity @e[type=minecraft:item,tag=${g.tag}]`);
  const all = await score(`execute if entity @e[tag=${g.tag}]`);
  await rcon.cmd("scoreboard objectives remove mhb_proof");
  const proof: BaseProof = {
    pipes: { planned: g.pipes.length, present: n(present), connected: n(connected), extractors: g.extractors.length, destinationsFed: n(fed), destinations: g.destinations.length },
    drawers: { planned: g.drawers.length, present: n(drawersPresent), linked, fitDrawersFed: n(fitFed), importedFromBarrel: !stillInBarrel },
    entities: { mobs: all - items, items, planned: { mobs: plan.spec.mobs, items: plan.spec.items } },
    buildS: +buildS.toFixed(1), settleS,
  };
  log(`  proof: ${JSON.stringify(proof)}`);
  const bad: string[] = [];
  if (proof.pipes.present < proof.pipes.planned || proof.pipes.connected < proof.pipes.planned) bad.push(`pipes ${proof.pipes.present} present, ${proof.pipes.connected} connected of ${proof.pipes.planned}`);
  if (plan.spec.pipes > 0 && plan.spec.extractors > 0 && proof.pipes.destinationsFed === 0) bad.push("no destination barrel received an item: the network does not move items");
  if (proof.drawers.present < proof.drawers.planned || proof.drawers.linked < proof.drawers.planned) bad.push(`drawers ${proof.drawers.present} present, ${proof.drawers.linked} linked of ${proof.drawers.planned}`);
  if (plan.spec.drawers > 0 && (!proof.drawers.importedFromBarrel || proof.drawers.fitDrawersFed === 0)) bad.push(`the AE2 import bus did not move ${FITS} through the storage bus into a drawer (barrel emptied: ${proof.drawers.importedFromBarrel}, drawers changed: ${proof.drawers.fitDrawersFed})`);
  // bees inside hives are block data, not entities, until they fly out; hostiles may fight; allow a margin
  if (proof.entities.items < plan.spec.items || proof.entities.mobs < plan.spec.mobs * 0.8) bad.push(`entities ${proof.entities.mobs} mobs (of ${plan.spec.mobs}), ${proof.entities.items} items (of ${plan.spec.items})`);
  if (bad.length) throw new RunFailure(`the lived-in base does not work as planned: ${bad.join("; ")}`);
  return proof;
}
