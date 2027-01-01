// The run lifecycle against real processes, one test per incident class in docs/HISTORY.md Stage 0 (Calcite's bench-common.sh
// promises the same: one exit path, every child stopped). Fake children are tiny bun scripts so this runs anywhere in
// seconds; those that mostly wait for a child to be given up on wait together. The OOM case needs a systemd user session (build host) and is skipped elsewhere.
import { test, expect, beforeAll } from "bun:test";
import { mkdirSync, writeFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { Run } from "./run.ts";
import { machine, preflight, PreflightError, ROOT } from "./machine.ts";

const T = join(ROOT, ".runs", "test-run");
const script = (name: string, body: string) => { const p = join(T, `${name}.ts`); writeFileSync(p, body); return p; };
let run: Run;
beforeAll(() => { rmSync(T, { recursive: true, force: true }); mkdirSync(T, { recursive: true }); run = new Run("test"); run.machine = machine(); });

// a child that prints a line per stdin line and exits on "stop" (a server's console)
const CONSOLE = `for await (const l of console) { if (l === "stop") process.exit(0); console.log("got " + l); }`;

test("an exit is named: exit code and last lines", async () => {
  const c = run.spawn("exit3", [process.execPath, script("exit3", `console.log("loading the world"); console.error("boom: missing file x"); process.exit(3);`)], { cwd: T, quiet: true });
  const e = await c.exited;
  expect(e.code).toBe(3);
  const d = c.describeExit();
  expect(d).toContain("exit code 3");
  expect(d).toContain("boom: missing file x");
  expect(d).toContain(c.logPath);
});

test("a SIGKILL nobody in the tool sent is called out (the OOM-killer / memory-limit case without a cgroup)", async () => {
  const c = run.spawn("selfkill", [process.execPath, script("selfkill", `console.log("allocating"); process.kill(process.pid, "SIGKILL");`)], { cwd: T, quiet: true });
  const e = await c.exited;
  expect(e.signal).toBe("SIGKILL");
  expect(c.describeExit()).toContain("nothing in this tool sent SIGKILL");
});

test("stop: console line first, and a clean exit needs nothing more", async () => {
  const c = run.spawn("console", [process.execPath, script("console", CONSOLE)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  c.write(["hello"]);
  const e = await c.stop({ stallS: 3 });
  expect(e.code).toBe(0);
  expect(e.signal).toBeNull();
  expect(c.lines).toContain("got hello");
});

test.concurrent("stop never cuts off a child that is still working at exit (the JVM exit hook / AOT cache dump)", async () => {
  const done = join(T, "hook-done");
  // on "stop": 5 s of CPU work (an exit hook writing a cache), then a file, then exit 0
  const c = run.spawn("exithook", [process.execPath, script("exithook", `for await (const l of console) if (l === "stop") { const t = Date.now(); let x = 0; while (Date.now() - t < 5000) x += Math.sqrt(x + 1); require("node:fs").writeFileSync(${JSON.stringify(done)}, String(x)); process.exit(0); }`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  const t0 = Date.now();
  const e = await c.stop({ stallS: 2 }); // a 2 s stall window, yet the 5 s of work must finish
  expect(e.code).toBe(0);
  expect(e.signal).toBeNull();
  expect(existsSync(done)).toBe(true);
  expect(Date.now() - t0).toBeGreaterThan(4500);
}, 20_000);

test.concurrent("stop escalates: ignored console -> SIGTERM (handled) on stall", async () => {
  const c = run.spawn("termer", [process.execPath, script("termer", `process.on("SIGTERM", () => { console.log("term handled"); process.exit(0); }); setInterval(() => {}, 1000);`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  await Bun.sleep(300);
  const t0 = Date.now();
  const e = await c.stop({ stallS: 2 });
  expect(e.code).toBe(0);
  expect(c.lines).toContain("term handled");
  expect(Date.now() - t0).toBeLessThan(8000);
}, 20_000);

test.concurrent("stop escalates to SIGKILL for a hung child, in bounded time", async () => {
  const c = run.spawn("hung", [process.execPath, script("hung", `process.on("SIGTERM", () => {}); setInterval(() => {}, 1000);`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  await Bun.sleep(300);
  const t0 = Date.now();
  const e = await c.stop({ stallS: 2 });
  expect(e.signal).toBe("SIGKILL");
  expect(e.requested).toBe(true);
  expect(Date.now() - t0).toBeLessThan(10_000);
}, 20_000);

// ATM10 8.7 after `stop`: the server thread spins in ChunkMap.processUnloads at 100% CPU, prints and writes nothing,
// never exits; CPU alone counted as progress, so the stop never reached SIGTERM (agent-atm10 report, 2026-12-14).
test.concurrent("stop escalates to SIGKILL for a child that spins (CPU busy, nothing written), in bounded time", async () => {
  const c = run.spawn("spinner", [process.execPath, script("spinner", `process.on("SIGTERM", () => {}); for await (const l of console) if (l === "stop") { let x = 0; for (;;) x += Math.sqrt(x + 1); }`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  await Bun.sleep(300);
  const t0 = Date.now();
  const e = await c.stop({ stallS: 2, spinS: 3 });
  expect(e.signal).toBe("SIGKILL");
  expect(Date.now() - t0).toBeLessThan(15_000);
}, 30_000);

test.concurrent("a busy exit that keeps writing (a world save) is not mistaken for a spin", async () => {
  const out = join(T, "save-out");
  // on "stop": 6 s of CPU work writing a chunk to a file every ~100 ms, then exit 0; spinS is 3
  const c = run.spawn("saver", [process.execPath, script("saver", `const fs = require("node:fs"); for await (const l of console) if (l === "stop") { const t = Date.now(); let x = 0, last = 0; while (Date.now() - t < 6000) { x += Math.sqrt(x + 1); if (Date.now() - last > 100) { fs.appendFileSync(${JSON.stringify(out)}, "chunk\\n"); last = Date.now(); } } process.exit(0); }`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  const e = await c.stop({ stallS: 2, spinS: 3 });
  expect(e.code).toBe(0);
  expect(e.signal).toBeNull();
}, 30_000);

test.concurrent("a chatty child with nothing to save (the bot swarm) that ignores stop is killed, not waited on forever", async () => {
  // keeps printing and writing, ignores "stop" and SIGTERM: under progress counting this would wait forever
  const c = run.spawn("chatty", [process.execPath, script("chatty", `process.on("SIGTERM", () => {}); setInterval(() => console.log("packet"), 50); for await (const l of console) {}`)], { cwd: T, stdin: "pipe", stopLine: "stop", quiet: true });
  await Bun.sleep(300);
  const t0 = Date.now();
  const e = await c.stop({ stallS: 2, progress: false });
  expect(e.signal).toBe("SIGKILL");
  expect(Date.now() - t0).toBeLessThan(15_000);
}, 30_000);

test.concurrent("the whole process group stops, not just the leader", async () => {
  const c = run.spawn("tree", ["bash", "-c", "sleep 300 & sleep 300 & wait"], { cwd: T, quiet: true });
  await Bun.sleep(300);
  const pids = c.pids();
  expect(pids.length).toBeGreaterThanOrEqual(3);
  await c.stop({ stallS: 1 });
  await Bun.sleep(200);
  for (const p of pids) expect(existsSync(`/proc/${p}/stat`) && !/\) Z /.test(readFileSync(`/proc/${p}/stat`, "utf8"))).toBe(false);
}, 20_000);

test("died() fails a wait the moment the child exits", async () => {
  const c = run.spawn("dies", [process.execPath, script("dies", `setTimeout(() => process.exit(7), 300);`)], { cwd: T, quiet: true });
  const t0 = Date.now();
  await expect(Promise.race([c.died(), Bun.sleep(60_000)])).rejects.toThrow(/exit code 7/);
  expect(Date.now() - t0).toBeLessThan(5000);
});

test.skipIf(!machine().systemd)("an OOM kill in a capped scope is named (systemd machines)", async () => {
  const c = run.spawn("oom", [process.execPath, script("oom", `const a = []; for (;;) a.push(Buffer.alloc(16 << 20, 1));`)], { cwd: T, memoryMaxMb: 128, quiet: true });
  const e = await c.exited;
  expect(e.oomKills).toBeGreaterThan(0);
  expect(c.describeExit()).toContain("OOM killer");
}, 30_000);

test("preflight lists every problem at once, with its fix, in well under a second", async () => {
  const t0 = performance.now();
  const err = await preflight("t", { bins: ["definitely-not-a-binary"], vanilla: ["0.0.0-not-pinned"], files: [{ path: "/nonexistent/x.jar", what: "input jar", fix: "make it" }], jdks: [99] }).catch((e) => e);
  expect(err).toBeInstanceOf(PreflightError);
  const msg = (err as Error).message;
  expect(msg).toContain("definitely-not-a-binary");
  expect(msg).toContain("bun tools/pin.ts vanilla 0.0.0-not-pinned");
  expect(msg).toContain("input jar not found at /nonexistent/x.jar: make it");
  expect(msg).toContain("bun tools/pin.ts jdk 99");
  expect(performance.now() - t0).toBeLessThan(1000);
});

test.concurrent("an RCON request to a frozen server ends with the cause instead of waiting forever", async () => {
  const { Rcon } = await import("./server.ts");
  const { createServer } = await import("node:net");
  const silent = createServer(() => {}); // accepts, never answers: a SIGSTOPped JVM's RCON port looks like this
  await new Promise<void>((r) => silent.listen(0, "127.0.0.1", () => r()));
  const port = (silent.address() as any).port;
  const c = run.spawn("frozen", ["sleep", "infinity"], { cwd: T });
  const t0 = Date.now();
  const err = await Rcon.connect(port, "x", c, 2).then(() => null, (e) => e as Error);
  expect(err?.message).toContain("stopped answering RCON");
  expect(Date.now() - t0).toBeLessThan(6000);
  await c.stop({ stallS: 1 });
  silent.close();
}, 30_000);

test.concurrent("--no-wait runs still queue for the server slot: a second game run waits until the first one ends (build host load 37, 2026-12-14)", async () => {
  const cache = join(T, "slot-cache");
  rmSync(cache, { recursive: true, force: true });
  const holder = script("slot-holder", `import { acquireServerSlot } from ${JSON.stringify(join(ROOT, "tools/lib/lock.ts"))};
await acquireServerSlot(() => {}, "first");
console.log("held");
for await (const l of console) { if (l === "stop") process.exit(0); }`);
  const waiter = script("slot-waiter", `import { acquireServerSlot } from ${JSON.stringify(join(ROOT, "tools/lib/lock.ts"))};
await acquireServerSlot((m) => console.log(m), "second");
console.log("got slot");`);
  const env = { ...process.env, MCHYPER_CACHE: cache };
  const a = Bun.spawn(["bun", holder], { env, stdin: "pipe", stdout: "pipe" });
  const ra = a.stdout.getReader();
  expect(new TextDecoder().decode((await ra.read()).value)).toContain("held");
  const b = Bun.spawn(["bun", waiter], { env, stdout: "pipe" });
  const out: string[] = [];
  const rb = b.stdout.getReader();
  const gotSlot = (async () => { for (;;) { const r = await rb.read(); if (r.done) return; out.push(new TextDecoder().decode(r.value)); if (out.join("").includes("got slot")) return; } })();
  // the waiter says who holds the slot, and does not get it while the holder lives
  for (let i = 0; i < 100 && !out.join("").includes("waiting for the server-slot lease held by"); i++) await Bun.sleep(50); // watch-run: ok (test reads a child's stdout)
  expect(out.join("")).toContain("held by: " + a.pid + " first");
  expect(out.join("")).not.toContain("got slot");
  a.stdin.write("stop\n"); a.stdin.end();
  await a.exited;
  await gotSlot;
  expect(out.join("")).toContain("got slot");
  await b.exited;
}, 30_000);
