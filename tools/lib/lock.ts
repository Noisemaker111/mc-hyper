// Cross-process locks for the shared box (Track 1's request in docs/requests.md): one exclusive "box" lease held by
// bench/oracle/netbench from the quiet-box gate until their scopes stop, and per-port reservations so two tools never
// pick the same port pair even when one stacks with --no-wait. A lock is a file created with O_EXCL holding the owner's
// pid; a file whose pid is dead is stale and taken over. Waiting watches the lock directory for the file to go away.
import { openSync, writeSync, closeSync, readFileSync, unlinkSync, mkdirSync, watch } from "node:fs";
import { join, dirname } from "node:path";
import { CACHE } from "./fetch.ts";
import { onCleanup } from "./server.ts";

const LOCKS = join(CACHE, "locks");

const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch (e: any) { return e?.code === "EPERM"; } };

/** Creates the lock file if free or stale; returns false if a live process holds it. */
function tryTake(path: string, note: string): boolean {
  mkdirSync(dirname(path), { recursive: true });
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const fd = openSync(path, "wx");
      writeSync(fd, `${process.pid} ${note}\n`);
      closeSync(fd);
      return true;
    } catch (e: any) {
      if (e?.code !== "EEXIST") throw e;
      const pid = Number(readFileSync(path, "utf8").split(" ")[0]);
      if (pid === process.pid) return true;
      if (pid && alive(pid)) return false;
      try { unlinkSync(path); } catch {} // stale: owner died without releasing
    }
  }
  return false;
}

function release(path: string) {
  try { if (Number(readFileSync(path, "utf8").split(" ")[0]) === process.pid) unlinkSync(path); } catch {}
}

/** Resolves when something changes in the lock directory, or after `recheckMs` so a holder that died is noticed. */
function changed(recheckMs: number) {
  return new Promise<void>((res) => {
    const w = watch(LOCKS, () => { w.close(); clearTimeout(t); res(); });
    const t = setTimeout(() => { w.close(); res(); }, recheckMs); // liveness recheck of a holder that may have died; watch-run: ok
  });
}

let boxHeld: (() => void) | null = null;

/** Exclusive lease on the box for one measured run. Re-entrant within a process; released by releaseBox() or on exit. */
export async function acquireBox(log: (m: string) => void, note: string) {
  if (boxHeld) return;
  const path = join(LOCKS, "box.lock");
  for (let i = 0; !tryTake(path, note); i++) {
    if (i === 0) log(`waiting for the box lease held by: ${readFileSync(path, "utf8").trim()}`);
    await changed(5000);
  }
  const remove = onCleanup(async () => release(path));
  boxHeld = () => { release(path); remove(); };
}

export function releaseBox() { boxHeld?.(); boxHeld = null; }

/** Reserves a port pair (game port p and RCON p+1) for this process until releasePort(p). */
export function reservePort(p: number): boolean {
  const path = join(LOCKS, `port-${p}.lock`);
  if (!tryTake(path, "port")) return false;
  onCleanup(async () => release(path));
  return true;
}

export function releasePort(p: number) { release(join(LOCKS, `port-${p}.lock`)); }
