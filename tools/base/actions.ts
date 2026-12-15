// Scripted player actions on the lived-in base while bench measures (Jon: "placing a block and doing something with
// it, and lagging the whole server"), and what each one cost in ticks.
//   pipe-place / pipe-break  a pipe placed at the far end of the big Pipez network, then broken the next turn
//   ae2-insert               a stack that fits put into the import bus's barrel: AE2 moves it through the storage bus
//   click                    a bot right-clicks the Functional Storage controller holding an item that fits nowhere
// One action every everyS seconds, in turn. Every action is typed on the server console, so it runs inside a tick
// (console input is handled in the tick; RCON commands run between ticks and would not show in the tick times), or, for
// the click, arrives as a real use-item-on packet from a protocol bot.
import type { Server } from "../lib/server.ts";
import { summary } from "../lib/stats.ts";
import { FITS, type ActionKind, type BasePlan } from "./plan.ts";

export interface ActionEvent { kind: ActionKind; at: number }

export function startActions(o: { server: Server; plan: BasePlan; click?: (x: number, y: number, z: number, face: number) => void; log: (m: string) => void }) {
  const { server, plan } = o, g = plan.geo, sp = plan.spec;
  const at = (p: { x: number; y: number; z: number }) => `${p.x} ${p.y} ${p.z}`;
  const turns = [...(sp.pipes > 0 ? ["pipe"] : []), ...(sp.drawers > 0 ? ["ae2"] : []), ...(sp.drawers > 0 && o.click ? ["click"] : [])];
  const events: ActionEvent[] = [];
  let stopping = false, wake!: () => void, pipeIn = false;
  const woken = new Promise<void>((r) => { wake = r; });
  const loop = (async () => {
    for (let i = 0; turns.length && !stopping; i++) {
      await Promise.race([Bun.sleep(sp.actions.everyS * 1000), woken, server.child!.died()]); // watch-run: ok (the action schedule is the clock)
      if (stopping) break;
      const turn = turns[i % turns.length];
      const t = Date.now();
      if (turn === "pipe") {
        server.console([pipeIn ? `setblock ${at(g.pipeExt)} minecraft:air` : `setblock ${at(g.pipeExt)} ${g.pipeExtBlock}`]);
        events.push({ kind: pipeIn ? "pipe-break" : "pipe-place", at: t });
        pipeIn = !pipeIn;
      } else if (turn === "ae2") {
        server.console([`item replace block ${at(g.ae2Source)} container.26 with ${FITS} 16`]);
        events.push({ kind: "ae2-insert", at: t });
      } else {
        o.click!(g.controller.x, g.controller.y, g.controller.z, g.clickFace);
        events.push({ kind: "click", at: t });
      }
    }
  })();
  o.log(`scripted actions: ${turns.join(", ") || "none"}, one every ${sp.actions.everyS} s`);
  return {
    async stop() {
      stopping = true; wake();
      await loop;
      if (pipeIn) server.console([`setblock ${at(g.pipeExt)} minecraft:air`]);
      return events;
    },
  };
}

/** Per action kind: the worst tick in the windowS after each action (probe lines cover one second each, so a window
 * starts up to a second before the action), and the ticks outside every action window ("quiet": what the base costs
 * by itself). */
export function actionCosts(events: ActionEvent[], probe: { ts: number; ticks: number[] }[], windowS: number) {
  const inWindow = (ts: number) => events.some((e) => ts > e.at && ts <= e.at + windowS * 1000);
  const quietMs = probe.filter((p) => !inWindow(p.ts)).flatMap((p) => p.ticks.map((n) => n / 1e6));
  const quiet = summary(quietMs, 2);
  const byKind: Record<string, { n: number; worstMs: ReturnType<typeof summary>; overQuietP50Ms: number | null; each: number[] }> = {};
  for (const kind of [...new Set(events.map((e) => e.kind))]) {
    const each = events.filter((e) => e.kind === kind).map((e) => {
      const ticks = probe.filter((p) => p.ts > e.at && p.ts <= e.at + windowS * 1000).flatMap((p) => p.ticks.map((n) => n / 1e6));
      return ticks.length ? +Math.max(...ticks).toFixed(2) : NaN;
    }).filter((x) => Number.isFinite(x));
    const w = summary(each, 2);
    byKind[kind] = { n: each.length, worstMs: w, overQuietP50Ms: w.p50 !== null && quiet.p50 !== null ? +(w.p50 - quiet.p50).toFixed(2) : null, each };
  }
  return { windowS, quiet, byKind };
}
