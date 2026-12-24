// Cross-process locks for the shared box: one exclusive "box" lease (one measured run at a time, see run.lease()) and
// per-port reservations so two tools never pick the same port pair even when one stacks with --no-wait. A lock is a
// file created with O_EXCL holding the owner's pid; a file whose pid is dead is stale and taken over. Waiting watches the
// lock directory for the file to go away. Every lock this process holds is released on exit, whatever the exit path.
import { openSync, writeSync, closeSync, readFileSync, unlinkSync, mkdirSync, watch } from "node:fs";
import { join, dirname } from "node:path";
import { CACHE } from "./machine.ts";

const LOCKS = join(CACHE, "locks");
const held = new Set<string>();
process.on("exit", () => releaseAllLocks());

const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch (e: any) { return e?.code === "EPERM"; } };

/** Creates the lock file if free or stale; returns false if a live process holds it. */
function tryTake(path: string, note: string): boolean {
  mkdirSync(dirname(path), { recursive: true });
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const fd = openSync(path, "wx");
      writeSync(fd, `${process.pid} ${note}\n`);
      closeSync(fd);
      held.add(path);
      return true;
    } catch (e: any) {
      if (e?.code !== "EEXIST") throw e;
      let pid = 0;
      try { pid = Number(readFileSync(path, "utf8").split(" ")[0]); } catch { continue; }
      if (pid === process.pid) { held.add(path); return true; }
      if (pid && alive(pid)) return false;
      try { unlinkSync(path); } catch {} // stale: owner died without releasing
    }
  }
  return false;
}

function release(path: string) {
  held.delete(path);
  try { if (Number(readFileSync(path, "utf8").split(" ")[0]) === process.pid) unlinkSync(path); } catch {}
}

export function releaseAllLocks() { for (const p of [...held]) release(p); }

/** Resolves when something changes in the lock directory, or after `recheckMs` so a holder that died is noticed. */
function changed(recheckMs: number) {
  return new Promise<void>((res) => {
    const w = watch(LOCKS, () => { w.close(); clearTimeout(t); res(); });
    const t = setTimeout(() => { w.close(); res(); }, recheckMs); // liveness recheck of a holder that may have died; watch-run: ok
  });
}

/** Exclusive lease on the box for one measured run. Re-entrant within a process; released by releaseAllLocks() (run
 * end) or process exit. `check` throws to abandon the wait (Ctrl-C). */
export async function acquireBox(log: (m: string) => void, note: string, check: () => void = () => {}) {
  await acquire("box", log, note, check);
}

/** The server slot: one Minecraft server (or other game JVM run) on this host at a time, taken by every run, --no-wait
 * included. --no-wait skips only the measured-run lease and the quiet-CPU wait, never this: on 2026-12-14 two stacked
 * ATM10 correctness runs (8 GB each) took the shared build host, which serves live ARK players, to load 37 on 8 cores. */
export async function acquireServerSlot(log: (m: string) => void, note: string, check: () => void = () => {}) {
  await acquire("server-slot", log, note, check);
}

async function acquire(name: string, log: (m: string) => void, note: string, check: () => void) {
  const path = join(LOCKS, `${name}.lock`);
  if (held.has(path)) return;
  for (let i = 0; !tryTake(path, note); i++) {
    check();
    if (i === 0) { let who = "?"; try { who = readFileSync(path, "utf8").trim(); } catch {} log(`waiting for the ${name} lease held by: ${who}`); }
    await changed(5000);
  }
}

export function releaseBox() { release(join(LOCKS, "box.lock")); }

/** Reserves a port pair (game port p and RCON p+1) for this process until releasePort(p) or exit. */
export function reservePort(p: number): boolean { return tryTake(join(LOCKS, `port-${p}.lock`), "port"); }
export function releasePort(p: number) { release(join(LOCKS, `port-${p}.lock`)); }
